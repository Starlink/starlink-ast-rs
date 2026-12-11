// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The Stc classes read from STC-X documents through an XmlChan: their
//! classes, Frames, attributes, bounds, AstroCoords elements, uncertainties,
//! transformations and overlaps.
//!
//! Ported from `reference/starlink-ast/ast_tester/teststc.c`, one test per C
//! function, each C check an assertion whose message names it ("Error 1a" and
//! so on), in C's order.
//! The documents are read at run time from
//! `tests/fixtures/programs/teststc/teststc_eg<N>.xml`.
//! Divergences from the C:
//!
//! - C runs the functions in one program and stops at the first failure; each
//!   is a test here, and a failing check panics.
//! - C names some checks twice within a function (Example1's "Error 25b",
//!   Example2's and Example3's "Error 1b", Example2's and Example3's
//!   "Error 3d"); each message here adds what the check is about.
//! - C reads attributes by name.
//!   The port has no attribute strings outside its `attribute-strings`
//!   feature, so each is read with its typed accessor:
//!   an attribute of a numbered axis, such as `Domain(3)` or `System(1)`, of
//!   the Frame that holds the axis (C's primary Frame, found by walking the
//!   CmpFrame), an attribute without an axis that the Region's CmpFrame does
//!   not have, such as `TimeScale` or `StdOfRest`, of the component Frame
//!   that has it, and `Class` with `AnyObject`'s variant or a downcast.
//!   A setting is made with the typed setter inside `with_integrity`, as C's
//!   `astSet` on a Region makes it through the Region's integrity.
//! - `astGetD` reads `Epoch(n)` as the decimal year C formats, Besselian
//!   before 1984 and Julian after, and `RestFreq(n)` in GHz; the port's
//!   accessors give an MJD and Hz, converted here by those rules.
//!   C formats `ObsLon` and `ObsLat` with an FK5 SkyFrame whose second axis
//!   has the format `dms.2`, after a letter for the sign, and so does
//!   `geodetic` here.
//! - C compares strings with trailing spaces removed (`strcmpTrim`), and so
//!   does `assert_trim`; the Label of the time axis of `teststc_eg4.xml` ends
//!   in a space.
//! - C's `checkdump` writes the Object with `astToString` and reads it back
//!   with `astFromString`; here it is written as a Native dump and read back
//!   with `from_native_string`, then compared as C compares it: the two dumps
//!   must be equal, or else the two Regions must overlap as identical.
//!   The overlap decides for the Objects whose AstroCoords Regions are stored
//!   without their comments, which reading back adds to the KeyMap's dump.
//! - C's `astTranN` points are passed as one column per axis, as C's
//!   `in[coord][point]` arrays hold them.
//! - A tolerance is used where C has one and no other; C compares a
//!   difference with `>`, so a NaN passes in C and fails here.

use std::path::Path;

use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::error::{AstResult, ErrorCode};
use starlink_ast::frames::{
    CmpFrame, DynFrame, Frame, FrameRef, FrameSearch, SkyFrame, SkySystem, SpecFrame, TimeFrame,
    TimeScale, TimeSystem,
};
use starlink_ast::keymap::KeyMap;
use starlink_ast::mappings::{Mapping, UnitMap};
use starlink_ast::regions::{
    DynRegion, Interval, Overlap, Prism, Region, STC_ERROR, STC_NAME, STC_RES, STC_SIZE, Stc,
    StcKind,
};
use starlink_ast::{AnyObject, Channel, XmlChan, from_native_string};

use super::common::native_dump;

// ---------------------------------------------------------------------------
// The C test's helpers.
// ---------------------------------------------------------------------------

/// The text of `teststc_eg<n>.xml` (C's `puteg`).
fn puteg(n: u32) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/programs/teststc")
        .join(format!("teststc_eg{n}.xml"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Read `teststc_eg<n>.xml` through a new XmlChan, with Strict set when
/// `strict` gives it, returning what the read gave and the XmlChan's
/// warnings (C's `xmlread`).
fn xmlread_with(n: u32, strict: Option<bool>) -> (AstResult<Option<AnyObject>>, Option<KeyMap>) {
    let mut chan = XmlChan::from_string(&puteg(n));
    if let Some(strict) = strict {
        chan.config_mut().set_strict(strict);
    }
    let result = chan.read();
    (result, chan.warnings())
}

/// The Object `teststc_eg<n>.xml` reads to through a default XmlChan.
fn xmlread(n: u32) -> AnyObject {
    match xmlread_with(n, None).0 {
        Ok(Some(obj)) => obj,
        other => panic!("xmlread: Failed to read STC object from XmlChan ({other:?})."),
    }
}

/// `obj` as a Region.
fn region(obj: &AnyObject) -> &dyn Region {
    obj.as_region().expect("the Object is a Region")
}

/// `map` simplified (C's `astSimplify`).
fn simplify(map: &dyn Mapping) -> AnyObject {
    let simp = map.simplify().expect("astSimplify");
    AnyObject::from_mapping(simp.as_ref()).expect("the simplified Mapping is an Object")
}

/// `obj` simplified.
fn simplify_obj(obj: &AnyObject) -> AnyObject {
    simplify(obj.as_mapping().expect("the Object is a Mapping"))
}

/// `obj` negated, then simplified (C's `astNegate` and `astSimplify`).
fn negate_simplify(obj: &AnyObject) -> AnyObject {
    let mut reg = region(obj).clone_region();
    reg.negate();
    let map: &dyn Mapping = reg.as_ref();
    simplify(map)
}

/// `stc` simplified, which keeps its class.
fn simplify_stc<K: StcKind>(stc: &Stc<K>) -> Stc<K> {
    let simp = (stc as &dyn Mapping).simplify().expect("astSimplify");
    (*simp)
        .as_any()
        .downcast_ref::<Stc<K>>()
        .unwrap_or_else(|| panic!("simplifying an {} gave another class", K::CLASS))
        .clone()
}

/// C's `astOverlap` code for `overlap`.
fn overlap_code(overlap: Overlap) -> i32 {
    match overlap {
        Overlap::Incomparable => 0,
        Overlap::None => 1,
        Overlap::FirstInside => 2,
        Overlap::SecondInside => 3,
        Overlap::Partial => 4,
        Overlap::Same => 5,
        Overlap::Negation => 6,
    }
}

/// The overlap code of `a` with `b`.
fn overlap(a: &dyn Region, b: &dyn Region) -> i32 {
    overlap_code(a.overlap(b).expect("astOverlap"))
}

/// C's `checkdump`: `obj` written, read back and written again gives the
/// same text, or else the Object read back overlaps `obj` as identical.
fn checkdump(obj: &AnyObject, text: &str) {
    let s1 = native_dump(obj).unwrap_or_else(|e| panic!("{text}: {e}"));
    let obj2 = from_native_string(&s1).unwrap_or_else(|e| panic!("{text}: {e}"));
    let s2 = native_dump(&obj2).ok();
    if s2.as_deref() != Some(s1.as_str()) {
        let code = overlap(region(obj), region(&obj2));
        assert_eq!(code, 5, "{text}: checkdump overlap: {code}");
    }
}

/// C's `strcmpTrim` check: `got` with trailing spaces removed is `want`,
/// else the check `what` fails.
fn assert_trim(got: &str, want: &str, what: &str) {
    assert_eq!(got.trim_end_matches(' '), want, "{what}");
}

/// C's `fabs( got - want ) > tol` check, which fails the check `what`.
fn near(what: &str, got: f64, want: f64, tol: f64) {
    assert!(
        (got - want).abs() <= tol,
        "{what}: {got:.15e} should be {want:.15e} within {tol:e}"
    );
}

/// The component Frame of `frame` that holds `axis` (1-based), and the
/// axis there: C's `astPrimaryFrame`, which an attribute of a numbered
/// axis is read from.
fn primary(frame: &dyn Frame, axis: usize) -> (&dyn Frame, usize) {
    match frame.as_any().downcast_ref::<CmpFrame>() {
        Some(cmp) => {
            let orig = cmp.perm()[axis - 1];
            if orig < cmp.naxes1() {
                primary(cmp.frame1(), orig + 1)
            } else {
                primary(cmp.frame2(), orig - cmp.naxes1() + 1)
            }
        }
        None => (frame, axis),
    }
}

/// [`primary`], for changing the component.
fn primary_mut(frame: &mut dyn Frame, axis: usize) -> &mut dyn Frame {
    if frame.as_any().is::<CmpFrame>() {
        let cmp = frame.as_any_mut().downcast_mut::<CmpFrame>().unwrap();
        let orig = cmp.perm()[axis - 1];
        let naxes1 = cmp.naxes1();
        if orig < naxes1 {
            primary_mut(cmp.frame1_mut(), orig + 1)
        } else {
            primary_mut(cmp.frame2_mut(), orig - naxes1 + 1)
        }
    } else {
        frame
    }
}

/// A copy of the Frame holding `axis` of the Frame `reg` represents.
fn axis_frame(reg: &dyn Region, axis: usize) -> DynFrame {
    primary(reg.get_region_frame().as_ref(), axis).0.snapshot()
}

/// `frame` as a `T`.
fn class<T: 'static>(frame: &dyn Frame) -> &T {
    frame.as_any().downcast_ref::<T>().unwrap_or_else(|| {
        panic!(
            "{} is not a {}",
            frame.attr_class(),
            std::any::type_name::<T>()
        )
    })
}

/// The `Domain(axis)` attribute of `reg`.
fn domain(reg: &dyn Region, axis: usize) -> String {
    axis_frame(reg, axis).domain().to_owned()
}

/// The `Title(axis)` attribute of `reg`.
fn title(reg: &dyn Region, axis: usize) -> String {
    axis_frame(reg, axis).title().expect("Title")
}

/// The `System(axis)` attribute of `reg`.
fn system(reg: &dyn Region, axis: usize) -> String {
    axis_frame(reg, axis)
        .system_string()
        .expect("System")
        .unwrap_or_default()
        .to_owned()
}

/// The `Epoch(axis)` attribute of `reg` as `astGetD` gives it: a decimal
/// year, Besselian before 1984 and Julian from then on, which is how a
/// TimeFrame gives an MJD Epoch as a year.
fn epoch_year(reg: &dyn Region, axis: usize) -> f64 {
    let mut t = TimeFrame::new(TimeSystem::Mjd);
    t.set_epoch_mjd(axis_frame(reg, axis).epoch_mjd());
    t.epoch_year()
}

/// The component of `reg`'s Frame that holds `axis`, as a SpecFrame: where
/// the SpecFrame attributes of `reg` are read.
fn spec(reg: &dyn Region, axis: usize) -> SpecFrame {
    class::<SpecFrame>(axis_frame(reg, axis).as_ref()).clone()
}

/// The TimeFrame holding `axis` of `reg`'s Frame.
fn time(reg: &dyn Region, axis: usize) -> TimeFrame {
    class::<TimeFrame>(axis_frame(reg, axis).as_ref()).clone()
}

/// The SkyFrame holding `axis` of `reg`'s Frame.
fn sky(reg: &dyn Region, axis: usize) -> SkyFrame {
    class::<SkyFrame>(axis_frame(reg, axis).as_ref()).clone()
}

/// An ObsLon or ObsLat value as C's `astGetC` formats it: the letter `pos`
/// or `neg` for the sign, then the magnitude formatted by an FK5 SkyFrame
/// whose second axis has the format `dms.2`.
fn geodetic(angle: f64, pos: char, neg: char) -> String {
    let mut fmt = SkyFrame::new(SkySystem::Fk5);
    fmt.set_format_str(2, "dms.2").unwrap();
    if angle < 0.0 {
        format!("{neg}{}", fmt.format(2, -angle).unwrap())
    } else {
        format!("{pos}{}", fmt.format(2, angle).unwrap())
    }
}

/// `angle` put into the range -pi to +pi, as C's `palDrange` puts ObsLon.
fn drange(angle: f64) -> f64 {
    use std::f64::consts::PI;
    let w = angle % (2.0 * PI);
    if w.abs() >= PI {
        w - (2.0 * PI).copysign(angle)
    } else {
        w
    }
}

/// Whether converting from `from` to `to` (C's `astConvert`) gives a
/// FrameSet, and if so whether its Mapping simplifies to a UnitMap.
fn converts_by_unit_map(from: &dyn Region, to: &dyn Region) -> Option<bool> {
    let mut a = from.clone_region();
    let mut b: DynRegion = to.clone_region();
    let to_frame: &mut dyn Frame = b.as_mut();
    let fs = a.convert_to(to_frame, &[]).expect("astConvert")?;
    let map = fs
        .mapping(FrameRef::Base, FrameRef::Current)
        .expect("astGetMapping");
    let simp = map.simplify().expect("astSimplify");
    Some((*simp).as_any().is::<UnitMap>())
}

/// `obj` transforms the points whose axis values `input` gives, one slice
/// per axis, as a Region does: the points `inside` unchanged (else the
/// check `err_in` fails) and every other point to bad values (else
/// `err_out` fails).
fn check_tran(obj: &dyn Region, input: &[&[f64]], inside: &[usize], err_in: &str, err_out: &str) {
    let pts = PointSet::from_columns(input).unwrap();
    let map: &dyn Mapping = obj;
    let out = map.transform(&pts, true).expect("astTranN");
    for i in 0..pts.npoint() {
        for (j, axis) in input.iter().enumerate() {
            let got = out.axis(j)[i];
            if inside.contains(&i) {
                assert_eq!(got, axis[i], "{err_in}: point {} axis {}", i + 1, j + 1);
            } else {
                assert_eq!(got, BAD_VALUE, "{err_out}: point {} axis {}", i + 1, j + 1);
            }
        }
    }
}

/// The Region stored under `key` in `km`, if any.
fn km_region(km: &KeyMap, key: &str) -> Option<AnyObject> {
    km.get_0a(key).expect("astMapGet0A").flatten()
}

// ---------------------------------------------------------------------------
// The C test's functions.
// ---------------------------------------------------------------------------

// teststc.c:186-259.
#[test]
fn misc() {
    let obj1 = simplify_obj(&xmlread(6));
    checkdump(&obj1, "checkdump 1");

    let obj2 = simplify_obj(&xmlread(7));
    checkdump(&obj2, "checkdump 2");

    let code = overlap(region(&obj1), region(&obj2));
    assert_eq!(code, 4, "Error 1: Overlap is {code} (should be 4)");

    let obj2 = simplify_obj(&xmlread(8));
    checkdump(&obj2, "checkdump 3");

    let code = overlap(region(&obj1), region(&obj2));
    assert_eq!(code, 3, "Error 2: Overlap is {code} (should be 3)");

    let code = overlap(region(&obj2), region(&obj1));
    assert_eq!(code, 2, "Error 3: Overlap is {code} (should be 2)");

    let obj2 = xmlread(9);
    let code = overlap(region(&obj1), region(&obj2));
    assert_eq!(code, 1, "Error 4: Overlap is {code} (should be 1)");

    let obj2 = xmlread(10);
    let map = obj2.as_mapping().unwrap();
    let (xo, yo) = map.tran2(&[2.4958208], &[0.73303829], true).unwrap();
    assert!(
        xo[0] == 2.4958208 && yo[0] == 0.73303829,
        "Error 5: ({}, {})",
        xo[0],
        yo[0]
    );

    let (xo, yo) = map.tran2(&[2.4958208], &[-0.73303829], true).unwrap();
    assert!(
        xo[0] == BAD_VALUE && yo[0] == BAD_VALUE,
        "Error 6: ({}, {})",
        xo[0],
        yo[0]
    );
}

// teststc.c:263-672.
#[test]
fn example1() {
    // An STCResourceProfile, read and simplified (:282-287).
    let obj = simplify_obj(&xmlread(1));

    // Written out and read back (:290).
    checkdump(&obj, "checkdump 1");

    // Negated and simplified twice (:293-296).
    let obj = negate_simplify(&obj);
    let obj = negate_simplify(&obj);

    // :299-304.
    let AnyObject::StcResourceProfile(mut obj) = obj else {
        panic!("Error 1: not an StcResourceProfile");
    };
    assert!(
        (*obj.get_stc_region()).as_any().is::<Interval>(),
        "Error 1a: the Stc does not hold an Interval"
    );

    // The time scale, origin and bounds, TT then TAI then TT (:307-344).
    assert_trim(
        time(&obj, 3).timescale().as_str(),
        "TT",
        "Error 0a: timescale",
    );
    near(
        "Error 0b: TimeOrigin",
        time(&obj, 3).time_origin_cur().unwrap(),
        51382.6666666,
        1.0e-7,
    );
    let (lbnd, _) = obj.get_region_bounds().unwrap();
    assert_eq!(lbnd[2], 0.0, "Error 0c: time lower bound");

    obj.with_integrity(|f| class_mut::<TimeFrame>(primary_mut(f, 3)).set_timescale(TimeScale::Tai))
        .unwrap();
    assert_trim(
        time(&obj, 3).timescale().as_str(),
        "TAI",
        "Error 0d: timescale",
    );
    near(
        "Error 0e: TimeOrigin",
        time(&obj, 3).time_origin_cur().unwrap(),
        51382.6662941667,
        1.0e-7,
    );
    let (lbnd, _) = obj.get_region_bounds().unwrap();
    near("Error 0f: time lower bound", lbnd[2], 0.0, 1.0e-6);

    obj.with_integrity(|f| class_mut::<TimeFrame>(primary_mut(f, 3)).set_timescale(TimeScale::Tt))
        .unwrap();
    let mut obj = simplify_stc(&obj);
    assert_trim(
        time(&obj, 3).timescale().as_str(),
        "TT",
        "Error 0g: timescale",
    );
    near(
        "Error 0h: TimeOrigin",
        time(&obj, 3).time_origin_cur().unwrap(),
        51382.6666666,
        1.0e-7,
    );
    let (lbnd, _) = obj.get_region_bounds().unwrap();
    near("Error 0i: time lower bound", lbnd[2], 0.0, 1.0e-6);

    // The other attributes (:347-399).
    assert_eq!(obj.fill_factor(), 0.02, "Error 1b: fillfactor");
    assert_trim(Frame::ident(&obj), "AllSky-CXO", "Error 1c: ident");
    assert_trim(&domain(&obj, 3), "TIME", "Error 2: domain(3)");
    assert_trim(&title(&obj, 3), "Time", "Error 2a: title(3)");
    assert_trim(
        &obj.label(3).unwrap(),
        "Modified Julian Date offset from 1999-07-23 16:00:00",
        "Error 2b: label(3)",
    );
    assert_trim(&domain(&obj, 1), "SKY", "Error 3: domain(1)");
    assert_trim(&system(&obj, 1), "ICRS", "Error 3a: system(1)");
    assert_trim(
        &obj.label(1).unwrap(),
        "Right ascension",
        "Error 3b: label(1)",
    );
    assert_trim(&obj.label(2).unwrap(), "Declination", "Error 3c: label(2)");
    assert_trim(&title(&obj, 2), "Space", "Error 3d: title(2)");
    assert_trim(&domain(&obj, 2), "SKY", "Error 4: domain(2)");
    assert_trim(&domain(&obj, 4), "SPECTRUM", "Error 5: domain(4)");
    assert_trim(&system(&obj, 4), "ENER", "Error 5a: system(4)");
    assert_trim(
        spec(&obj, 4).std_of_rest().as_str(),
        "Topocentric",
        "Error 5b: stdofrest",
    );
    assert_trim(
        &title(&obj, 4),
        "Energy (Topocentric)",
        "Error 5c: title(4)",
    );
    assert_trim(&obj.unit(4).unwrap(), "keV", "Error 5d: unit(4)");
    assert_eq!(obj.naxes(), 4, "Error 6: naxes");

    // Eight points, of which the third and sixth are inside (:401-448).
    check_tran(
        &obj,
        &[
            &[10.0, -10.0, 0.0, -1.0, 10.0, -10.0, 0.0, -1.0],
            &[10.0, 10.0, 0.0, 1.0, 10.0, 10.0, 0.0, 1.0],
            &[-0.1, 0.1, 100.0, -100.0, -1000.0, 1000.0, 10.0, -10.0],
            &[0.11, 0.11, 0.13, 0.13, 9.9, 9.9, 10.1, 10.1],
        ],
        &[2, 5],
        "Error 7",
        "Error 8",
    );

    // The AstroCoords element (:451-457).
    assert_eq!(obj.get_stc_n_coord(), 1, "Error 25: number of AstroCoords");
    let km = obj.get_stc_coord(1).unwrap();
    assert_eq!(
        km.map_size(),
        4,
        "Error 25b: size of the AstroCoords KeyMap"
    );

    // Its error Region (:459-491).
    let Some(r) = km_region(&km, STC_ERROR) else {
        panic!("Error 26: no error Region");
    };
    let AnyObject::BoxRegion(r) = r else {
        panic!("Error 27: the error Region is not a Box");
    };
    assert_eq!(r.naxes(), 4, "Error 28: naxes of the error Region");
    match converts_by_unit_map(&obj, &r) {
        None => panic!("Error 29: no conversion to the error Region"),
        Some(unit) => assert!(unit, "Error 30: the conversion is not a UnitMap"),
    }
    let (lbnd, ubnd) = r.get_region_bounds().unwrap();
    near("Error 31a", lbnd[0], -2.42406841e-06, 0.0001e-6);
    near("Error 31b", ubnd[0], 2.42406841e-06, 0.0001e-6);
    near("Error 31c", lbnd[1], -2.42406841e-06, 0.0001e-6);
    near("Error 31d", ubnd[1], 2.42406841e-06, 0.0001e-6);
    near("Error 31e", 0.5 * (ubnd[2] + lbnd[2]), 0.0, 1.0e-10);
    near(
        "Error 31e2",
        0.5 * (ubnd[2] - lbnd[2]),
        0.578703703718e-09,
        1.0e-15,
    );
    near("Error 31g", lbnd[3], 5.01, 0.00001);
    near("Error 31h", ubnd[3], 5.11, 0.00001);

    // The axis names (:493-506).
    let Some(names) = km.get_1c(STC_NAME).unwrap() else {
        panic!("Error 32: no axis names");
    };
    assert_eq!(names.len(), 4, "Error 33: number of axis names");
    assert_eq!(names[0], "Position", "Error 34a");
    assert_eq!(names[1], "Position", "Error 34b");
    assert_eq!(names[2], "Time", "Error 34c");
    assert_eq!(names[3], "Energy", "Error 34d");

    // Its resolution Region (:508-540).
    let Some(r) = km_region(&km, STC_RES) else {
        panic!("Error 35: no resolution Region");
    };
    let AnyObject::BoxRegion(r) = r else {
        panic!("Error 36: the resolution Region is not a Box");
    };
    assert_eq!(r.naxes(), 4, "Error 37: naxes of the resolution Region");
    match converts_by_unit_map(&obj, &r) {
        None => panic!("Error 38: no conversion to the resolution Region"),
        Some(unit) => assert!(unit, "Error 39: the conversion is not a UnitMap"),
    }
    let (lbnd, ubnd) = r.get_region_bounds().unwrap();
    near("Error 40a", lbnd[0], -1.2120342e-06, 0.0001e-6);
    near("Error 40b", ubnd[0], 1.2120342e-06, 0.0001e-6);
    near("Error 40c", lbnd[1], -1.2120342e-06, 0.0001e-6);
    near("Error 40d", ubnd[1], 1.2120342e-06, 0.0001e-6);
    near("Error 40e", 86400.0 * (ubnd[2] - lbnd[2]), 1.6e-5, 1.0e-10);
    near("Error 40f", 0.5 * (ubnd[2] + lbnd[2]), 0.0, 1.0e-10);
    near("Error 40g", lbnd[3], 5.05, 0.00001);
    near("Error 40h", ubnd[3], 5.07, 0.00001);

    // Its size Region (:542-574).
    let Some(r) = km_region(&km, STC_SIZE) else {
        panic!("Error 41: no size Region");
    };
    let AnyObject::BoxRegion(r) = r else {
        panic!("Error 42: the size Region is not a Box");
    };
    assert_eq!(r.naxes(), 4, "Error 43: naxes of the size Region");
    match converts_by_unit_map(&obj, &r) {
        None => panic!("Error 44: no conversion to the size Region"),
        Some(unit) => assert!(unit, "Error 45: the conversion is not a UnitMap"),
    }
    let (lbnd, ubnd) = r.get_region_bounds().unwrap();
    near("Error 46a", lbnd[0], -0.00242406841, 0.01e-6);
    near("Error 46b", ubnd[0], 0.00242406841, 0.01e-6);
    near("Error 46c", lbnd[1], -0.00242406841, 0.01e-6);
    near("Error 46d", ubnd[1], 0.00242406841, 0.01e-6);
    near("Error 46e", 86400.0 * (ubnd[2] - lbnd[2]), 1000.0, 1.0e-10);
    near("Error 46f", 0.5 * (ubnd[2] + lbnd[2]), 0.0, 1.0e-10);
    near("Error 46g", lbnd[3], 4.06, 0.001);
    near("Error 46h", ubnd[3], 6.06, 0.001);

    // A copy given the Epoch 2005 while not Adaptive, then changed to
    // galactic coordinates (:577-584). C reads "2005" as a Julian epoch.
    let mut obj2 = obj.clone();
    obj2.set_adaptive(false);
    let epoch = {
        let mut t = TimeFrame::new(TimeSystem::Mjd);
        t.set_epoch_year(2005.0);
        t.epoch_mjd()
    };
    obj2.with_integrity(|f| f.set_epoch_mjd(epoch)).unwrap();
    obj2.clear_adaptive();
    obj2.with_integrity(|f| {
        class_mut::<SkyFrame>(primary_mut(f, 1)).set_system(SkySystem::Galactic);
        Ok(())
    })
    .unwrap();

    // :586-592.
    assert_eq!(
        obj2.get_stc_n_coord(),
        1,
        "Error 25b: number of AstroCoords in the galactic copy"
    );
    let km = obj2.get_stc_coord(1).unwrap();
    assert_eq!(
        km.map_size(),
        3,
        "Error 25bb: size of the AstroCoords KeyMap"
    );

    // Its error Region, mapped into galactic coordinates (:594-626).
    let Some(r) = km_region(&km, STC_ERROR) else {
        panic!("Error 26b: no error Region");
    };
    let AnyObject::Prism(r) = r else {
        panic!("Error 27b: the error Region is not a Prism");
    };
    assert_eq!(r.naxes(), 4, "Error 28b: naxes of the error Region");
    match converts_by_unit_map(&obj2, &r) {
        None => panic!("Error 29b: no conversion to the error Region"),
        Some(unit) => assert!(unit, "Error 30b: the conversion is not a UnitMap"),
    }
    let (lbnd, ubnd) = r.get_region_bounds().unwrap();
    near("Error 31ab", lbnd[0], 1.68139639, 1.0e-7);
    near("Error 31bb", ubnd[0], 1.68140922, 1.0e-7);
    near("Error 31cb", lbnd[1], -1.05049161, 1.0e-7);
    near("Error 31db", ubnd[1], -1.05048523, 1.0e-7);
    near(
        "Error 31eb",
        0.5 * 86400.0 * (ubnd[2] - lbnd[2]),
        5.0e-5,
        1.0e-10,
    );
    near(
        "Error 31fb",
        0.5 * 86400.0 * (ubnd[2] + lbnd[2]),
        0.0,
        1.0e-10,
    );
    near("Error 31gb", lbnd[3], 5.01, 0.000001);
    near("Error 31hb", ubnd[3], 5.11, 0.000001);

    // The axis names are gone once the system has changed (:629-630).
    assert!(
        km.get_1c(STC_NAME).unwrap().is_none(),
        "Error 32b: the axis names are still present"
    );

    // The uncertainty (:633-656).
    let unc = obj.get_unc(true).unwrap();
    let Some(unc) = unc else {
        panic!("Error 9: no uncertainty");
    };
    assert!(
        unc.get_unc(false).unwrap().is_none(),
        "Error 9a: the uncertainty has an uncertainty"
    );
    let (lbnd, ubnd) = unc.get_region_bounds().unwrap();
    near("Error 10", lbnd[0], -2.42406841e-06, 0.0000001e-06);
    near("Error 11", lbnd[1], -2.42406841e-06, 0.0000001e-06);
    near("Error 13", lbnd[3], 0.07, 0.0001);
    near("Error 14", ubnd[0], 2.42406841e-06, 0.0000001e-06);
    near("Error 15", ubnd[1], 2.42406841e-06, 0.0000001e-06);
    near("Error 17", ubnd[3], 0.17, 0.0001);

    // :658-660.
    let set = obj.set_unit(4, "J");
    assert!(set.is_ok(), "Error 20: setting Unit(4) to J: {set:?}");

    // The reference position is not set (:663-667).
    assert!(!spec(&obj, 4).test_ref_ra(), "Error 21: RefRA(4) is set");
    assert!(!spec(&obj, 4).test_ref_dec(), "Error 22: RefDec(4) is set");
}

/// `frame` as a `T`, for changing it.
fn class_mut<T: 'static>(frame: &mut dyn Frame) -> &mut T {
    let name = frame.attr_class();
    frame
        .as_any_mut()
        .downcast_mut::<T>()
        .unwrap_or_else(|| panic!("{name} is not a {}", std::any::type_name::<T>()))
}

// teststc.c:676-722.
#[test]
fn example1b() {
    // Strict: the document gives AST__BADIN (:687-696).
    match xmlread_with(1, Some(true)).0 {
        Err(e) => assert_eq!(e.code(), ErrorCode::Badin, "Error 1: {e}"),
        Ok(obj) => panic!("Error 1: read with Strict set gave {obj:?}"),
    }

    // Not Strict: the document gives warnings (:699-715).
    let (result, warns) = xmlread_with(1, Some(false));
    assert!(
        matches!(result, Ok(Some(_))),
        "xmlread: Failed to read STC object from XmlChan."
    );
    let Some(warns) = warns else {
        panic!("Error 2: no warnings");
    };
    assert_eq!(warns.map_size(), 5, "Error 3: number of warnings");
    let Some(value) = warns.get_0c("Warning_1").unwrap() else {
        panic!("Error 4: no Warning_1");
    };
    let expected = "astRead(XmlChan): Warning whilst reading a Position2D element: \
                    contains more than one <Size> element. AST can only use the first";
    assert!(
        value.starts_with(expected),
        "Error 5: Warning_1 is {value:?}"
    );
}

/// The axis values of the twelve points of `Example2` and `Example3`, which
/// differ only in their time and spectral values `time` and `spec`.
// The C test's values, of which 1.5707 is near pi/2 by chance.
#[allow(clippy::approx_constant)]
fn twelve_points<'a>(time: &'a [f64; 12], spec: &'a [f64; 12]) -> [&'a [f64]; 5] {
    const RA: [f64; 12] = [
        4.71238, 4.71240, 4.71238, 4.71238, 4.71238, 4.71238, 1.5709, 1.5707, 1.5709, 1.5709,
        1.5709, 1.5709,
    ];
    const DEC: [f64; 12] = [
        1.2216, 1.2216, 1.2218, 1.2216, 1.2216, 1.2216, 0.3492, 0.3492, 0.3490, 0.3492, 0.3492,
        0.3492,
    ];
    const REDSHIFT: [f64; 12] = [
        9999.9, 9999.9, 9999.9, 9999.9, 9999.9, 10000.1, 5000.0, 5000.0, 5000.0, 5000.0, 5000.0,
        1000.0,
    ];
    [&RA, &DEC, time, spec, &REDSHIFT]
}

/// The checks `Example2` and `Example3` share on the attributes of the
/// StcCatalogEntryLocation they read; `title3` is `Title(3)`, which Example3
/// does not check.
fn catalog_entry_attributes<K: StcKind>(obj: &Stc<K>, title3: Option<&str>) {
    assert_eq!(obj.fill_factor(), 1.0, "Error 1b: fillfactor");
    assert_trim(Frame::ident(obj), "RA6-18hDec20-70deg", "Error 1c: ident");
    assert_trim(&domain(obj, 3), "TIME", "Error 2: domain(3)");
    if let Some(title3) = title3 {
        assert_trim(&title(obj, 3), title3, "Error 2a: title(3)");
    }
    assert_trim(
        &obj.label(3).unwrap(),
        "Julian Date offset from 1968-05-23 12:00:00",
        "Error 2b: label(3)",
    );
    assert_trim(&domain(obj, 1), "SKY", "Error 3: domain(1)");
    assert_trim(&system(obj, 1), "FK4", "Error 3a: system(1)");
    assert_trim(
        &obj.label(1).unwrap(),
        "Right ascension",
        "Error 3b: label(1)",
    );
    assert_trim(&obj.label(2).unwrap(), "Declination", "Error 3c: label(2)");
    assert_trim(&title(obj, 2), "PosEq", "Error 3d: title(2)");
    assert_eq!(sky(obj, 1).equinox_year(), 1950.0, "Error 3d: Equinox");
    assert_trim(&domain(obj, 2), "SKY", "Error 4: domain(2)");
    assert_trim(&domain(obj, 4), "SPECTRUM", "Error 5: domain(4)");
    assert_trim(&system(obj, 4), "WAVE", "Error 5a: system(4)");
    assert_trim(
        spec(obj, 4).std_of_rest().as_str(),
        "Topocentric",
        "Error 5b: stdofrest",
    );
    assert!(
        !axis_frame(obj, 4).test_title(),
        "Error 5c: title(4) is set"
    );
    assert_eq!(obj.naxes(), 5, "Error 6: naxes");
    assert_trim(&domain(obj, 5), "REDSHIFT", "Error 6a: domain(5)");
    assert_trim(&system(obj, 5), "VOPT", "Error 6b: system(5)");
    assert_trim(
        &obj.label(5).unwrap(),
        "Optical velocity",
        "Error 6c: label(5)",
    );
    assert_trim(&obj.unit(5).unwrap(), "km/s", "Error 6d: unit(5)");
    assert_trim(&obj.unit(4).unwrap(), "Angstrom", "Error 6e: unit(4)");
}

// teststc.c:726-897.
#[test]
fn example2() {
    // Read, simplified, negated and simplified twice, and written out and
    // read back (:737-745).
    let obj = simplify_obj(&xmlread(2));
    let obj = negate_simplify(&obj);
    let obj = negate_simplify(&obj);
    checkdump(&obj, "checkdump 1");

    // :748-757.
    let AnyObject::StcCatalogEntryLocation(obj) = obj else {
        panic!("Error 1: not an StcCatalogEntryLocation");
    };
    assert!(
        (*obj.get_stc_region()).as_any().is::<Interval>(),
        "Error 1a: the Stc does not hold an Interval"
    );
    assert!(
        obj.get_unc(false).unwrap().is_none(),
        "Error 1b: the Stc has an uncertainty"
    );

    // The other attributes (:760-825).
    assert_eq!(obj.naxes(), 5, "Error 1ab: naxes");
    catalog_entry_attributes(
        &obj,
        Some("Julian Date [TT] offset from 1968-05-23 12:00:00"),
    );

    // Twelve points, of which the first, seventh and twelfth are inside
    // (:827-879).
    let time = [
        1.0, 1.0, 1.0, -0.6, 1.0, 1.0, 999.6, 999.6, 999.6, 1000.4, 999.6, 999.6,
    ];
    let spec_values = [
        6499.9, 6499.9, 6499.9, 6499.9, 6500.1, 6499.9, 5000.1, 5000.1, 5000.1, 5000.1, 4999.9,
        5000.1,
    ];
    check_tran(
        &obj,
        &twelve_points(&time, &spec_values),
        &[0, 6, 11],
        "Error 7",
        "Error 8",
    );

    // The reference values are not set (:882-889).
    assert!(!spec(&obj, 4).test_ref_ra(), "Error 9: RefRA(4) is set");
    assert!(!spec(&obj, 4).test_ref_dec(), "Error 10: RefDec(4) is set");
    assert!(
        !spec(&obj, 5).test_rest_freq(),
        "Error 14: RestFreq(5) is set"
    );
}

// teststc.c:901-1096.
#[test]
fn example3() {
    // Read, simplified, negated and simplified twice, and written out and
    // read back (:912-920).
    let obj = simplify_obj(&xmlread(3));
    let obj = negate_simplify(&obj);
    let obj = negate_simplify(&obj);
    checkdump(&obj, "checkdump 1");

    // :923-935.
    let AnyObject::StcCatalogEntryLocation(obj) = obj else {
        panic!("Error 1: not an StcCatalogEntryLocation");
    };
    let held = obj.get_stc_region();
    assert!(
        (*held).as_any().is::<Interval>(),
        "Error 1a: the Stc holds a {}",
        obj.region_class()
    );
    assert!(
        obj.get_unc(false).unwrap().is_none(),
        "Error 1b: the Stc has an uncertainty"
    );
    assert_eq!(obj.naxes(), 5, "Error 1ab: naxes");

    // The rest frequency of the redshift axis is that of 5000 Angstrom, in
    // GHz (:942-943).
    near(
        "Error A1: restfreq(5)",
        spec(&obj, 5).rest_freq() / 1.0e9,
        599584.916,
        0.001,
    );

    // The Epoch of every axis is JD 2440000 (:946-955).
    near(
        "Error B1: epoch(1)",
        epoch_year(&obj, 1),
        1968.39212,
        0.00001,
    );
    near(
        "Error B2: epoch(2)",
        epoch_year(&obj, 2),
        1968.39212,
        0.00001,
    );
    near(
        "Error B3: epoch(3)",
        epoch_year(&obj, 3),
        1968.39212,
        0.00001,
    );
    near(
        "Error B4: epoch(4)",
        epoch_year(&obj, 4),
        1968.39212,
        0.00001,
    );
    near(
        "Error B5: epoch(5)",
        epoch_year(&obj, 5),
        1968.39212,
        0.00001,
    );

    // The other attributes (:958-1020).
    catalog_entry_attributes(&obj, None);

    // Twelve points, of which the first, seventh and twelfth are inside
    // (:1022-1074).
    let time = [
        0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 39999.4, 0.0, 0.0,
    ];
    let spec_values = [
        5000.0, 5000.0, 5000.0, 5000.0, 6500.1, 5000.0, 5000.0, 5000.0, 5000.0, 5000.0, 4999.9,
        5000.0,
    ];
    check_tran(
        &obj,
        &twelve_points(&time, &spec_values),
        &[0, 6, 11],
        "Error 7",
        "Error 8",
    );

    // The reference values (:1077-1094).
    assert!(!spec(&obj, 4).test_ref_ra(), "Error 9: RefRA(4) is set");
    assert!(!spec(&obj, 4).test_ref_dec(), "Error 10: RefDec(4) is set");
    assert!(
        axis_frame(&obj, 4).test_epoch(),
        "Error 11: Epoch(4) is not set"
    );
    assert!(
        axis_frame(&obj, 1).test_epoch(),
        "Error 12: Epoch(1) is not set"
    );
    assert!(
        axis_frame(&obj, 2).test_epoch(),
        "Error 13: Epoch(2) is not set"
    );
    assert!(
        spec(&obj, 5).test_rest_freq(),
        "Error 14: RestFreq(5) is not set"
    );
}

// teststc.c:1100-1264.
#[test]
fn example4() {
    // Read, simplified, negated and simplified twice, and written out and
    // read back (:1112-1120).
    let obj = simplify_obj(&xmlread(4));
    let obj = negate_simplify(&obj);
    let obj = negate_simplify(&obj);
    checkdump(&obj, "checkdump 1");

    // :1123-1132.
    let AnyObject::StcSearchLocation(obj) = obj else {
        panic!("Error 1: not an StcSearchLocation");
    };
    assert!(
        (*obj.get_stc_region()).as_any().is::<Prism>(),
        "Error 1a: the Stc does not hold a Prism"
    );
    assert!(
        obj.get_unc(false).unwrap().is_none(),
        "Error 1b: the Stc has an uncertainty"
    );

    // The other attributes (:1135-1191).
    assert_eq!(obj.naxes(), 4, "Error 1ab: naxes");
    assert_eq!(obj.fill_factor(), 1.0, "Error 1b: fillfactor");
    assert_trim(Frame::ident(&obj), "M81", "Error 1c: ident");
    assert_trim(&domain(&obj, 3), "TIME", "Error 2: domain(3)");
    assert_trim(
        &obj.label(3).unwrap(),
        "Modified Julian Date offset from 1900-01-01",
        "Error 2b: label(3)",
    );
    assert_trim(&domain(&obj, 1), "SKY", "Error 3: domain(1)");
    assert_trim(&system(&obj, 1), "ICRS", "Error 3a: system(1)");
    assert_trim(
        &obj.label(1).unwrap(),
        "Right ascension",
        "Error 3b: label(1)",
    );
    assert_trim(&obj.label(2).unwrap(), "Declination", "Error 3c: label(2)");
    assert_trim(&title(&obj, 2), "Equatorial", "Error 3d: title(2)");
    assert!(!sky(&obj, 1).test_equinox(), "Error 3d2: Equinox is set");
    assert_trim(&domain(&obj, 2), "SKY", "Error 4: domain(2)");
    assert_trim(&domain(&obj, 4), "SPECTRUM", "Error 5: domain(4)");
    assert_trim(&system(&obj, 4), "WAVE", "Error 5a: system(4)");
    assert_trim(
        spec(&obj, 4).std_of_rest().as_str(),
        "Barycentric",
        "Error 5b: stdofrest",
    );
    assert_trim(&title(&obj, 4), "Wavelength", "Error 5c: title(4)");
    assert_eq!(obj.naxes(), 4, "Error 6: naxes");
    assert_trim(&obj.unit(4).unwrap(), "Angstrom", "Error 6e: unit(4)");

    // :1193-1195.
    assert_trim(
        obj.get_region_frame().ident(),
        "ICRS-TT-BARY",
        "Error 7: Ident of the Region's Frame",
    );

    // The reference values (:1198-1211).
    assert!(!spec(&obj, 4).test_ref_ra(), "Error 9: RefRA(4) is set");
    assert!(!spec(&obj, 4).test_ref_dec(), "Error 10: RefDec(4) is set");
    assert!(
        !spec(&obj, 4).test_rest_freq(),
        "Error 14: RestFreq(4) is set"
    );
    near(
        "Error 12b: Epoch(3)",
        epoch_year(&obj, 3),
        1900.00051056532,
        0.0001,
    );
    near(
        "Error 12c: TimeOrigin",
        time(&obj, 3).time_origin_cur().unwrap(),
        15020.0,
        0.0001,
    );

    // Twelve points, of which the first and seventh are inside
    // (:1213-1259).
    check_tran(
        &obj,
        &[
            &[
                2.51126532207628,
                2.5094191311777,
                2.51126532207628,
                2.51126532207628,
                2.5094191311777,
                2.51126532207628,
                2.51682141503858,
                2.51524001365674,
                2.51682141503858,
                2.51682141503858,
                2.51524001365674,
                2.51682141503858,
            ],
            &[
                1.22218015796595,
                1.22248014367694,
                1.22218015796595,
                1.22218015796595,
                1.22248014367694,
                1.22218015796595,
                1.18868060989363,
                1.18830732379242,
                1.18868060989363,
                1.18868060989363,
                1.18830732379242,
                1.18868060989363,
            ],
            &[
                0.01, 0.01, 0.01, -0.2, -0.2, -0.2, 0.01, 0.01, 0.01, -0.2, -0.2, -0.2,
            ],
            &[
                4001.0, 4001.0, 3999.0, 4001.0, 4001.0, 3999.0, 6999.0, 6999.0, 7001.0, 6999.0,
                6999.0, 7001.0,
            ],
        ],
        &[0, 6],
        "Error 13c",
        "Error 14c",
    );
}

// teststc.c:1268-1408.
#[test]
fn example5() {
    // Read and written out and read back, then simplified, negated and
    // simplified twice, and written out and read back again (:1278-1289).
    let obj = xmlread(5);
    checkdump(&obj, "checkdump 2");
    let obj = simplify_obj(&obj);
    let obj = negate_simplify(&obj);
    let obj = negate_simplify(&obj);
    checkdump(&obj, "checkdump 1");

    // :1292-1297.
    let AnyObject::StcObsDataLocation(obj) = obj else {
        panic!("Error 1: not an StcObsDataLocation");
    };
    assert!(
        (*obj.get_stc_region()).as_any().is::<Prism>(),
        "Error 1a: the Stc does not hold a Prism"
    );

    // The other attributes (:1300-1347).
    assert_eq!(obj.fill_factor(), 1.0, "Error 1b: fillfactor");
    assert_trim(Frame::ident(&obj), "M81", "Error 1c: ident");
    assert_trim(&domain(&obj, 3), "TIME", "Error 2: domain(3)");
    assert_trim(
        &obj.label(3).unwrap(),
        "Modified Julian Date offset from 2004-07-15 08:23:56",
        "Error 2b: label(3)",
    );
    assert_trim(&domain(&obj, 1), "SKY", "Error 3: domain(1)");
    assert_trim(&system(&obj, 1), "ICRS", "Error 3a: system(1)");
    assert_trim(
        &obj.label(1).unwrap(),
        "Right ascension",
        "Error 3b: label(1)",
    );
    assert_trim(&obj.label(2).unwrap(), "Declination", "Error 3c: label(2)");
    assert_trim(&title(&obj, 2), "Equatorial", "Error 3d: title(2)");
    assert_trim(&domain(&obj, 2), "SKY", "Error 4: domain(2)");
    assert_trim(&domain(&obj, 4), "SPECTRUM", "Error 5: domain(4)");
    assert_trim(&system(&obj, 4), "WAVE", "Error 5a: system(4)");
    assert_trim(
        spec(&obj, 4).std_of_rest().as_str(),
        "Topocentric",
        "Error 5b: stdofrest",
    );
    assert_trim(&title(&obj, 4), "Wavelength", "Error 5c: title(4)");
    assert_trim(&obj.unit(4).unwrap(), "Angstrom", "Error 5d: unit(4)");
    assert_eq!(obj.naxes(), 4, "Error 6: naxes");

    // The centre and upper bounds of the Region (:1349-1369).
    let (mut lbnd, ubnd) = obj.get_region_bounds().unwrap();
    for (l, u) in lbnd.iter_mut().zip(&ubnd) {
        *l = 0.5 * (*l + u);
    }
    near("Error 10", lbnd[0], 2.59858948190075, 1e-06);
    near("Error 11", lbnd[1], 1.20541670934471, 1e-06);
    near("Error 12", lbnd[2], 0.0, 1e-5);
    near("Error 13", lbnd[3], 4600.0, 0.0001);
    near("Error 14", ubnd[0], 2.61080678666471, 1e-06);
    near("Error 15", ubnd[1], 1.2097800324747, 1e-06);
    near("Error 16", ubnd[2], 380.0, 1e-5);
    near("Error 17", ubnd[3], 4800.0, 0.0001);

    // The observatory position (:1371-1374).
    assert_trim(
        &geodetic(drange(obj.obs_lon()), 'E', 'W'),
        "W111:35:39.84",
        "Error 18: ObsLon",
    );
    assert_trim(
        &geodetic(obj.obs_lat(), 'N', 'S'),
        "N31:57:30.96",
        "Error 19: ObsLat",
    );

    // The centre and upper bounds of the uncertainty (:1376-1403).
    let Some(unc) = obj.get_unc(true).unwrap() else {
        panic!("Error 20: no uncertainty");
    };
    let (mut lbnd, ubnd) = unc.get_region_bounds().unwrap();
    for (l, u) in lbnd.iter_mut().zip(&ubnd) {
        *l = 0.5 * (*l + u);
    }
    near("Error 21", lbnd[0], 2.59858948190075, 1e-05);
    near("Error 22", lbnd[1], 1.20541670934471, 1e-05);
    near("Error 23", lbnd[2], 0.0, 1.0e-05);
    near("Error 24", lbnd[3], 4600.0, 0.0001);
    near("Error 25", ubnd[0], 2.59859209989462, 1e-05);
    near("Error 26", ubnd[1], 1.20541932733859, 1e-05);
    near("Error 27", ubnd[2], 0.380314321262176e-03, 1e-05);
    near("Error 28", ubnd[3], 4600.0002, 0.000001);
}
