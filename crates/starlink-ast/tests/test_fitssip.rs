// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A FITS header with a SIP distortion gives the right positions, whichever
//! `A` and `B` coefficients it has.
//!
//! The SIP convention describes a distortion as a correction. If `(u,v)` is
//! the offset of a pixel from the reference pixel, the distorted offset is
//!
//! ```text
//! U = u + sum( A_p_q * u^p * v^q )
//! V = v + sum( B_p_q * u^p * v^q )
//! ```
//!
//! and the header may also describe the opposite direction:
//!
//! ```text
//! u = U + sum( AP_p_q * U^p * V^q )
//! v = V + sum( BP_p_q * U^p * V^q )
//! ```
//!
//! A coefficient that is not in the header is zero. The first term of each
//! expression is not a coefficient, so it does not depend on what is in the
//! header. The tests read headers with various sets of coefficients and compare
//! the positions with those that they find themselves, from these expressions
//! and the definition of the TAN projection. They also check the `A_ORDER`,
//! `B_ORDER`, `AP_ORDER` and `BP_ORDER` keywords in the headers that a write
//! creates: the convention gives each a value of at least 2, and other software
//! may need both keywords of a pair even if one of the two axes has no
//! coefficients.
//!
//! The inverse of a distortion must be accurate, whether it is a polynomial
//! that is fitted to the forward transformation or is found by iteration, and a
//! header that is written must describe the same distortion as the original. Its
//! `AP` and `BP` coefficients must be accurate over the whole image, or be left
//! out.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testfitssip.c`, whose
//! functions are the tests here, without the prefix `test_`. The names of the
//! cases and the tolerances are those of the C.
//!
//! Divergence from the C: an error reported by the library, from a read or
//! from anything else, is a failure of the case in which it happens.

use starlink_ast::AnyObject;
use starlink_ast::channel::Channel;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::fitschan::{Encoding, FitsChan, SipReplace};
use starlink_ast::frames::{FrameRef, FrameSet};
use starlink_ast::mappings::{CmpMap, DynMapping, Mapping, PolyMap};
use std::f64::consts::TAU;

/// The number of pixels on each axis.
const NPIX: usize = 100;

/// The reference pixel. It is not at the center of the image, and is different
/// on the two axes.
const CRPIX: [f64; 2] = [40.5, 55.0];

/// The pixel size in degrees.
const CDELT: [f64; 2] = [-0.01, 0.01];

/// The celestial coordinates of the reference point in degrees.
const CRVAL: [f64; 2] = [10.0, 20.0];

/// The number of positions checked on each axis of the image.
const NPOS: usize = 5;

/// The largest acceptable error, in pixels, for a position that is given
/// exactly by the header.
const TOL: f64 = 1.0e-8;

/// The same for a position that involves a transformation which the library
/// finds itself, by iteration.
const ITERTOL: f64 = 1.0e-7;

/// The same for a header that has been written, in which the matrix includes
/// some of the distortion.
const MATTOL: f64 = 1.0e-6;

/// The same for an inverse that the library finds by fitting a polynomial,
/// inside the image.
const FITTOL: f64 = 1.0e-3;

/// The same within a tenth of the width of the image from its edge.
const EDGETOL: f64 = 1.0e-2;

/// The four sets of coefficients.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Set {
    A,
    B,
    Ap,
    Bp,
}

use Set::{A, Ap, B, Bp};

const SETS: [Set; 4] = [A, B, Ap, Bp];

impl Set {
    fn name(self) -> &'static str {
        match self {
            A => "A",
            B => "B",
            Ap => "AP",
            Bp => "BP",
        }
    }
}

/// A coefficient of a SIP polynomial: its set, the powers of `u` and `v` (or
/// `U` and `V`), and its value.
type Coeff = (Set, i32, i32, f64);

/// The quadratic coefficients selected by the bits of `mask`. `sets` is `A` and
/// `B` for the forward polynomials, and `AP` and `BP` for the inverse ones.
/// Every coefficient is different, so none can be mistaken for another.
fn quadratics(sets: [Set; 2], mask: u32) -> Vec<Coeff> {
    [
        (sets[0], 2, 0, 1.0e-4),
        (sets[0], 0, 2, -0.7e-4),
        (sets[1], 2, 0, 0.5e-4),
        (sets[1], 0, 2, -1.3e-4),
    ]
    .into_iter()
    .enumerate()
    .filter(|(bit, _)| mask >> bit & 1 == 1)
    .map(|(_, c)| c)
    .collect()
}

/// The names of the coefficients in a list.
fn describe(sip: &[Coeff]) -> String {
    if sip.is_empty() {
        return "no coefficients".into();
    }
    let names: Vec<String> = sip
        .iter()
        .map(|(set, p, q, _)| format!("{}_{p}_{q}", set.name()))
        .collect();
    names.join(" ")
}

/// The number of coefficients that a list has for one of the four sets.
fn count(sip: &[Coeff], set: Set) -> usize {
    sip.iter().filter(|c| c.0 == set).count()
}

/// The failures of a test, each with the name of its case.
#[derive(Default)]
struct Checks(Vec<String>);

impl Checks {
    fn fail(&mut self, case: &str, message: &str) {
        self.0.push(format!("{case}: {message}"));
    }

    fn finish(self) {
        assert!(
            self.0.is_empty(),
            "{} failures:\n{}",
            self.0.len(),
            self.0.join("\n")
        );
    }

    /// Read a FrameSet from a header, or record why there is none.
    fn read(&mut self, case: &str, fc: &mut FitsChan) -> Option<FrameSet> {
        match fc.read() {
            Ok(Some(AnyObject::FrameSet(fs))) => return Some(fs),
            Ok(_) => self.fail(case, "the header was not read"),
            Err(e) => self.fail(case, &format!("the header was not read: {e}")),
        }
        None
    }

    /// Write a FrameSet to a FitsChan that asks for a SIP distortion, for an
    /// image of `npix` pixels on each axis. The FitsChan already has the cards
    /// `old`, and formats values with `digits` digits. Returns `None`, having
    /// recorded a failure, if the FrameSet is not written. The first card of
    /// the FitsChan returned is the current one.
    fn write(
        &mut self,
        case: &str,
        fs: &FrameSet,
        npix: usize,
        digits: i32,
        old: &[String],
    ) -> Option<FitsChan> {
        let mut fc = FitsChan::new().unwrap();
        fc.set_encoding(Encoding::FitsWcs);
        fc.set_sip_ok(true);
        fc.set_fits_digits(digits);
        put(&mut fc, &format!("NAXIS1  = {npix}"));
        put(&mut fc, &format!("NAXIS2  = {npix}"));
        for card in old {
            put(&mut fc, card);
        }
        match fc.write(&AnyObject::FrameSet(fs.clone())) {
            Ok(1) => {
                fc.clear_card().unwrap();
                return Some(fc);
            }
            Ok(_) => self.fail(case, "the header was not written"),
            Err(e) => self.fail(case, &format!("the header was not written: {e}")),
        }
        None
    }

    /// Check that a Mapping from pixel to celestial coordinates applies the `A`
    /// and `B` polynomials of a header. If `invtol` is given, the Mapping must
    /// also recover the pixel positions, to within that many pixels.
    fn forward(
        &mut self,
        case: &str,
        map: &dyn Mapping,
        sip: &[Coeff],
        tol: f64,
        invtol: Option<f64>,
    ) {
        let step = (NPIX as f64 - 1.0) / (NPOS as f64 - 1.0);
        let pixels: Vec<[f64; 2]> = grid()
            .map(|(i, j)| [1.0 + i as f64 * step, 1.0 + j as f64 * step])
            .collect();
        let Some(world) = self.transform(case, map, &pixels, true) else {
            return;
        };
        let worst = pixels
            .iter()
            .zip(&world)
            .map(|(pixel, &position)| {
                let u = pixel[0] - CRPIX[0];
                let v = pixel[1] - CRPIX[1];
                let expected = sky(u + poly(sip, A, u, v), v + poly(sip, B, u, v));
                sky_distance(position, expected)
            })
            .fold(0.0, f64::max);
        if worst > tol {
            self.fail(
                case,
                &format!("sky positions are wrong by up to {worst:e} pixels"),
            );
        }

        let Some(invtol) = invtol else { return };
        let Some(back) = self.transform(case, map, &world, false) else {
            return;
        };
        let worst = largest_distance(&back, &pixels);
        if worst > invtol {
            self.fail(
                case,
                &format!(
                    "pixel positions are not recovered: they are wrong by up to {worst:e} pixels"
                ),
            );
        }
    }

    /// Check that the inverse of a Mapping from pixel to celestial coordinates
    /// applies the `AP` and `BP` polynomials of a header, to within `tol`
    /// pixels. If `fwdtol` is given, the forward transformation must also give
    /// the original sky positions for the pixel positions that the polynomials
    /// give, to within that many pixels.
    fn inverse(
        &mut self,
        case: &str,
        map: &dyn Mapping,
        sip: &[Coeff],
        tol: f64,
        fwdtol: Option<f64>,
    ) {
        let offsets: Vec<[f64; 2]> = grid()
            .map(|(i, j)| {
                let fraction = |k: usize| k as f64 / (NPOS as f64 - 1.0);
                [
                    (fraction(i) - 0.4) * NPIX as f64,
                    (fraction(j) - 0.55) * NPIX as f64,
                ]
            })
            .collect();
        let world: Vec<[f64; 2]> = offsets.iter().map(|&[u, v]| sky(u, v)).collect();
        let pixels: Vec<[f64; 2]> = offsets
            .iter()
            .map(|&[u, v]| {
                [
                    CRPIX[0] + u + poly(sip, Ap, u, v),
                    CRPIX[1] + v + poly(sip, Bp, u, v),
                ]
            })
            .collect();

        let Some(found) = self.transform(case, map, &world, false) else {
            return;
        };
        let worst = largest_distance(&found, &pixels);
        if worst > tol {
            self.fail(
                case,
                &format!("pixel positions are wrong by up to {worst:e} pixels"),
            );
        }

        let Some(fwdtol) = fwdtol else { return };
        let Some(found) = self.transform(case, map, &pixels, true) else {
            return;
        };
        let worst = found
            .iter()
            .zip(&world)
            .map(|(&a, &b)| sky_distance(a, b))
            .fold(0.0, f64::max);
        if worst > fwdtol {
            self.fail(
                case,
                &format!(
                    "sky positions are not recovered: they are wrong by up to {worst:e} pixels"
                ),
            );
        }
    }

    /// The largest error in pixels when a Mapping transforms the pixel
    /// positions of an image of `npix` pixels on each axis, and of a margin
    /// around it, to the sky and back.
    fn round_trip(&mut self, case: &str, map: &dyn Mapping, npix: usize, margin: f64) -> f64 {
        let pixels = image(npix, margin);
        self.transform(case, map, &pixels, true)
            .and_then(|world| self.transform(case, map, &world, false))
            .map_or(f64::INFINITY, |back| largest_distance(&back, &pixels))
    }

    /// Transform a list of positions, or record the error.
    fn transform(
        &mut self,
        case: &str,
        map: &dyn Mapping,
        positions: &[[f64; 2]],
        forward: bool,
    ) -> Option<Vec<[f64; 2]>> {
        match map.transform(&PointSet::from_rows(positions), forward) {
            Ok(out) => Some(
                (0..positions.len())
                    .map(|i| [out.axis(0)[i], out.axis(1)[i]])
                    .collect(),
            ),
            Err(e) => {
                self.fail(case, &format!("an error was reported: {e}"));
                None
            }
        }
    }

    /// Check the keywords that give the orders of the polynomials in a header
    /// that has been written. If the header has coefficients for either axis in
    /// some direction, both orders must be there. Each must be that of the
    /// highest order coefficient for the axis, or 2 if that is larger. If the
    /// header has no such coefficients, neither may be there. The keywords have
    /// no alternate form, so they must allow for the coefficients of every axis
    /// description.
    ///
    /// `sip` and `alt` hold the `A` and `B` coefficients that the primary
    /// description and alternate description "A" should have.
    fn orders(&mut self, case: &str, fc: &mut FitsChan, sip: &[Coeff], alt: &[Coeff]) {
        let mut ncoeff = [[0; 2]; 4];
        let mut highest = [2; 4];
        let mut order = [None; 4];
        for (iset, set) in SETS.into_iter().enumerate() {
            for (ialt, s) in ["", "A"].into_iter().enumerate() {
                for p in 0..=9 {
                    for q in 0..=9 {
                        fc.clear_card().unwrap();
                        let name = format!("{}_{p}_{q}{s}", set.name());
                        if fc.find_fits(&name, false).unwrap().is_some() {
                            ncoeff[iset][ialt] += 1;
                            highest[iset] = highest[iset].max(p + q);
                        }
                    }
                }
            }
            fc.clear_card().unwrap();
            order[iset] = fc
                .get_fits_i(Some(&format!("{}_ORDER", set.name())))
                .unwrap();
        }

        for (iset, set) in SETS.into_iter().enumerate() {
            let name = set.name();
            let first = iset - iset % 2;
            let any = ncoeff[first..first + 2].iter().flatten().any(|&n| n > 0);
            match order[iset] {
                Some(_) if !any => self.fail(
                    case,
                    &format!("{name}_ORDER is in a header with no such coefficients"),
                ),
                None if any => self.fail(case, &format!("there is no {name}_ORDER")),
                Some(found) if found != highest[iset] => self.fail(
                    case,
                    &format!("{name}_ORDER is {found}, not {}", highest[iset]),
                ),
                _ => {}
            }
        }

        for (iset, set) in [A, B].into_iter().enumerate() {
            let expected = [count(sip, set), count(alt, set)];
            if ncoeff[iset] != expected {
                self.fail(
                    case,
                    &format!(
                        "the numbers of {} coefficients in the primary and alternate \
                         descriptions are {:?}, not {expected:?}",
                        set.name(),
                        ncoeff[iset]
                    ),
                );
            }
        }
    }
}

/// The indices of the positions checked, with those of the first axis varying
/// fastest.
fn grid() -> impl Iterator<Item = (usize, usize)> {
    (0..NPOS * NPOS).map(|k| (k % NPOS, k / NPOS))
}

/// The positions of an 11 by 11 grid that covers an image of `npix` pixels on
/// each axis, and a margin around it.
fn image(npix: usize, margin: f64) -> Vec<[f64; 2]> {
    let value = |k: usize| 0.5 - margin + k as f64 * (npix as f64 + 2.0 * margin) / 10.0;
    (0..121).map(|k| [value(k % 11), value(k / 11)]).collect()
}

fn put(fc: &mut FitsChan, card: &str) {
    fc.put_fits(card, false).unwrap();
}

/// Append the cards of one axis description. `s` is the letter of an alternate
/// description, or an empty string for the primary one.
fn put_axes(fc: &mut FitsChan, s: &str, sip: &[Coeff]) {
    for (i, ctype) in ["RA---TAN-SIP", "DEC--TAN-SIP"].into_iter().enumerate() {
        let axis = i + 1;
        put(fc, &format!("CTYPE{axis}{s:<2}= '{ctype}'"));
        put(fc, &format!("CRPIX{axis}{s:<2}= {:.1}", CRPIX[i]));
        put(fc, &format!("CDELT{axis}{s:<2}= {:.2}", CDELT[i]));
        put(fc, &format!("CRVAL{axis}{s:<2}= {:.1}", CRVAL[i]));
    }
    put(fc, &format!("{:<8}= 'ICRS'", format!("RADESYS{s}")));

    for set in SETS {
        let name = set.name();
        let coeffs = || sip.iter().filter(move |c| c.0 == set);
        for (_, p, q, value) in coeffs() {
            let key = format!("{name}_{p}_{q}{s}");
            put(fc, &format!("{key:<8}= {value:.16E}"));
        }
        let order = coeffs().map(|c| c.1 + c.2).max().unwrap_or(0);
        if order > 0 {
            put(fc, &format!("{:<8}= {order}", format!("{name}_ORDER{s}")));
        }
    }
}

/// A FitsChan that holds a header with the given coefficients. If `alt` is
/// given, the header also has an alternate axis description "A" with those
/// coefficients.
fn header(sip: &[Coeff], alt: Option<&[Coeff]>) -> FitsChan {
    let mut fc = FitsChan::new().unwrap();
    put(&mut fc, "NAXIS   = 2");
    put(&mut fc, &format!("NAXIS1  = {NPIX}"));
    put(&mut fc, &format!("NAXIS2  = {NPIX}"));
    put_axes(&mut fc, "", sip);
    if let Some(alt) = alt {
        put_axes(&mut fc, "A", alt);
    }
    fc.clear_card().unwrap();
    fc
}

/// The value of the polynomial for one of the four sets of coefficients.
fn poly(sip: &[Coeff], set: Set, x: f64, y: f64) -> f64 {
    sip.iter()
        .filter(|c| c.0 == set)
        .map(|&(_, p, q, value)| value * x.powi(p) * y.powi(q))
        .sum()
}

/// The celestial coordinates, in radians, at a distorted offset from the
/// reference pixel. These are the equations that define a gnomonic projection.
fn sky(udist: f64, vdist: f64) -> [f64; 2] {
    let xi = (CDELT[0] * udist).to_radians();
    let eta = (CDELT[1] * vdist).to_radians();
    let (sin0, cos0) = CRVAL[1].to_radians().sin_cos();
    let den = cos0 - eta * sin0;
    [
        CRVAL[0].to_radians() + xi.atan2(den),
        (sin0 + eta * cos0).atan2(xi.hypot(den)),
    ]
}

/// The distance in pixels between two positions on the sky that are close to
/// each other. A bad position is a long way from anywhere.
fn sky_distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    if a.contains(&BAD_VALUE) {
        return f64::INFINITY;
    }
    let turns = ((a[0] - b[0]) / TAU).round();
    let dlon = (a[0] - b[0] - turns * TAU) * b[1].cos();
    dlon.hypot(a[1] - b[1]) / CDELT[1].to_radians()
}

/// The largest distance between corresponding positions in two lists. A bad
/// position in the first is a long way from anywhere.
fn largest_distance(found: &[[f64; 2]], expected: &[[f64; 2]]) -> f64 {
    found
        .iter()
        .zip(expected)
        .map(|(a, b)| {
            if a.contains(&BAD_VALUE) {
                f64::INFINITY
            } else {
                (a[0] - b[0]).hypot(a[1] - b[1])
            }
        })
        .fold(0.0, f64::max)
}

/// The Mapping from pixel coordinates to the Frame that has a given Ident.
fn ident_mapping(fs: &FrameSet, ident: &str) -> Option<DynMapping> {
    (1..=fs.nframe())
        .find(|&i| fs.frame(FrameRef::Index(i)).unwrap().ident() == ident)
        .map(|i| fs.mapping(FrameRef::Base, FrameRef::Index(i)).unwrap())
}

/// Every combination of the quadratic terms that depend on one axis, in the
/// primary description. The alternate description has the terms that the primary
/// one does not. Each header must also give the original pixel position when the
/// sky position is transformed back, and must do the same after it has been
/// written and read again.
#[test]
fn forward() {
    let mut checks = Checks::default();
    for mask in 0..16 {
        let sip = quadratics([A, B], mask);
        let alt = quadratics([A, B], 15 - mask);

        let case = describe(&sip);
        if let Some(fs) = checks.read(&case, &mut header(&sip, Some(&alt))) {
            checks.forward(&case, &fs, &sip, TOL, Some(FITTOL));

            let case = format!("{} in an alternate description", describe(&alt));
            match ident_mapping(&fs, "A") {
                Some(map) => checks.forward(&case, map.as_ref(), &alt, TOL, Some(FITTOL)),
                None => checks.fail(&case, "there is no Frame for it"),
            }
        }

        let case = format!("{}, after a write", describe(&sip));
        let Some(fs) = checks.read(&case, &mut header(&sip, None)) else {
            continue;
        };
        if let Some(mut fc) = checks.write(&case, &fs, NPIX, 15, &[]) {
            checks.orders(&case, &mut fc, &sip, &[]);
            fc.clear_card().unwrap();
            if let Some(fs) = checks.read(&case, &mut fc) {
                checks.forward(&case, &fs, &sip, ITERTOL, Some(FITTOL));
            }
        }
    }
    checks.finish();
}

/// Terms that involve the other axis, or both.
#[test]
fn cross() {
    let sips: [&[Coeff]; 7] = [
        &[(A, 1, 1, 1.0e-4)],
        &[(B, 1, 1, 1.0e-4)],
        &[(A, 1, 1, 1.0e-4), (B, 1, 1, -0.7e-4)],
        &[(A, 0, 1, 1.0e-2)],
        &[(B, 1, 0, 1.0e-2)],
        &[(A, 0, 1, 1.0e-2), (B, 1, 0, -0.7e-2)],
        &[(A, 1, 0, 1.0e-2), (B, 0, 1, -0.7e-2)],
    ];
    let mut checks = Checks::default();
    for sip in sips {
        let case = describe(sip);
        if let Some(fs) = checks.read(&case, &mut header(sip, None)) {
            checks.forward(&case, &fs, sip, TOL, Some(FITTOL));
        }
    }
    checks.finish();
}

/// The polynomials for the inverse direction. Those that a header supplies are
/// used as they are if SipReplace is zero, and the direction that has no
/// coefficients is then undefined. By default, a header that has polynomials
/// only for the inverse direction is given a forward transformation that is
/// found from them by iteration.
#[test]
fn inverse() {
    let mut checks = Checks::default();

    // With and without polynomials for the forward direction.
    for forward in [false, true] {
        for mask in 1..16 {
            let mut sip = Vec::new();
            if forward {
                sip.extend([(A, 1, 1, 1.0e-4), (B, 1, 1, -0.7e-4)]);
            }
            sip.extend(quadratics([Ap, Bp], mask));
            let case = describe(&sip);
            let mut fc = header(&sip, None);
            fc.set_sip_replace(SipReplace::No);
            let Some(fs) = checks.read(&case, &mut fc) else {
                continue;
            };
            checks.inverse(&case, &fs, &sip, TOL, None);
            if forward {
                checks.forward(&case, &fs, &sip, TOL, None);
            } else if fs.has_forward() {
                checks.fail(
                    &case,
                    "the forward transformation is defined, but the header has no \
                     coefficients for it",
                );
            }
        }
    }

    // The last two cases have a cross term for one axis and nothing for the
    // other.
    let mut sips: Vec<Vec<Coeff>> = (1..16).map(|mask| quadratics([Ap, Bp], mask)).collect();
    sips.push(vec![(Ap, 1, 1, 1.0e-4)]);
    sips.push(vec![(Bp, 1, 1, 1.0e-4)]);
    for sip in sips {
        let case = format!(
            "{} with a forward transformation found by iteration",
            describe(&sip)
        );
        if let Some(fs) = checks.read(&case, &mut header(&sip, None)) {
            checks.inverse(&case, &fs, &sip, TOL, Some(ITERTOL));
        }
    }

    // The inverse of a header that has none is found by iteration.
    for mask in 1..16 {
        let sip = quadratics([A, B], mask);
        let case = format!("{} and no inverse", describe(&sip));
        let mut fc = header(&sip, None);
        fc.set_sip_replace(SipReplace::No);
        if let Some(fs) = checks.read(&case, &mut fc) {
            checks.forward(&case, &fs, &sip, TOL, Some(ITERTOL));
        }
    }
    checks.finish();
}

/// A FitsChan that holds a header with a strong cubic distortion, for an image
/// of size `naxis`. If `poor` is set it also has `AP` and `BP` coefficients that
/// just reverse the signs of `A` and `B`, which is only a rough inverse. The
/// coefficients are multiplied by `scale`.
fn cubic_header(crpix: [f64; 2], poor: bool, scale: f64, naxis: Option<[usize; 2]>) -> FitsChan {
    let coeffs = [
        ("0_2", 2.9656e-06),
        ("0_3", 3.7746e-09),
        ("1_1", 2.1886e-05),
        ("1_2", -1.6847e-07),
        ("2_0", -2.3863e-05),
        ("2_1", -8.561e-09),
        ("3_0", -1.4172e-07),
    ];
    let mut fc = FitsChan::new().unwrap();
    if let Some([naxis1, naxis2]) = naxis {
        put(&mut fc, "NAXIS   = 2");
        put(&mut fc, &format!("NAXIS1  = {naxis1}"));
        put(&mut fc, &format!("NAXIS2  = {naxis2}"));
    }
    for card in [
        "CTYPE1  = 'RA---TAN-SIP'",
        "CTYPE2  = 'DEC--TAN-SIP'",
        &format!("CRPIX1  = {:.1}", crpix[0]),
        &format!("CRPIX2  = {:.1}", crpix[1]),
        "CD1_1   = -0.0003",
        "CD1_2   = 0.0001",
        "CD2_1   = 0.0001",
        "CD2_2   = 0.0003",
        "CRVAL1  = 202.5",
        "CRVAL2  = 47.2",
        "RADESYS = 'ICRS'",
    ] {
        put(&mut fc, card);
    }
    for (ab, factor) in [("A", 1.0), ("B", 0.7)] {
        put(&mut fc, &format!("{ab}_ORDER = 3"));
        if poor {
            put(&mut fc, &format!("{ab}P_ORDER= 3"));
        }
        for (powers, value) in coeffs {
            let value = scale * factor * value;
            put(
                &mut fc,
                &format!("{:<8}= {value:.16E}", format!("{ab}_{powers}")),
            );
            if poor {
                put(
                    &mut fc,
                    &format!("{:<8}= {:.16E}", format!("{ab}P_{powers}"), -value),
                );
            }
        }
    }
    fc.clear_card().unwrap();
    fc
}

/// Whether a FitsChan has a card with the given keyword.
fn has_card(fc: &mut FitsChan, keyword: &str) -> bool {
    fc.clear_card().unwrap();
    let found = fc.find_fits(keyword, false).unwrap().is_some();
    fc.clear_card().unwrap();
    found
}

/// The inverse of a distortion that a low order polynomial cannot describe
/// exactly, and the header that a write creates for it.
#[test]
fn accuracy() {
    const SIZE: usize = 256;
    let mut checks = Checks::default();
    let crpixes = [
        [128.0, 128.0],
        [1.0, 256.0],
        [600.0, 128.0],
        [-400.0, 700.0],
    ];
    let cases = crpixes.into_iter().flat_map(|crpix| {
        [false, true]
            .into_iter()
            .flat_map(move |poor| [1, 0, -1].map(|replace| (crpix, poor, replace)))
    });
    for (crpix, poor, replace) in cases {
        let case = format!(
            "a cubic distortion with CRPIX = {crpix:?}{}, SipReplace = {replace}",
            if poor { ", a poor AP and BP" } else { "" }
        );
        let mut fc = cubic_header(crpix, poor, 1.0, Some([SIZE; 2]));
        if replace != 1 {
            fc.set_sip_replace(replace.into());
        }
        let Some(fs) = checks.read(&case, &mut fc) else {
            continue;
        };

        // The inverse is exact unless it is a polynomial.
        let supplied = replace == 0 && poor;
        if !supplied {
            let worst = checks.round_trip(&case, &fs, SIZE, 0.0);
            if worst > if replace == 1 { FITTOL } else { ITERTOL } {
                checks.fail(
                    &case,
                    &format!(
                        "pixel positions are not recovered: they are wrong by up to \
                         {worst:e} pixels"
                    ),
                );
            }
        }

        // Write it to another header. The reference pixel must not change.
        let Some(mut fc) = checks.write(&case, &fs, SIZE, 17, &[]) else {
            continue;
        };
        for (keyword, expected) in ["CRPIX1", "CRPIX2"].into_iter().zip(crpix) {
            fc.clear_card().unwrap();
            let found = fc.get_fits_f(Some(keyword)).unwrap();
            if found.is_none_or(|v| (v - expected).abs() > ITERTOL) {
                checks.fail(
                    &case,
                    &format!("{keyword} in the header that was written is {found:?}"),
                );
            }
        }

        // Read the new header using its AP and BP coefficients. The sky
        // positions must be the original ones. The coefficients must be
        // accurate, unless they are those of the original header.
        if !has_card(&mut fc, "AP_ORDER") {
            checks.fail(&case, "there are no AP coefficients in the new header");
        }
        fc.set_sip_replace(SipReplace::No);
        let Some(fs2) = checks.read(&case, &mut fc) else {
            continue;
        };
        let pixels = image(SIZE, 0.0);
        if let (Some(world), Some(world2)) = (
            checks.transform(&case, &fs, &pixels, true),
            checks.transform(&case, &fs2, &pixels, true),
        ) {
            let worst = world
                .iter()
                .zip(&world2)
                .map(|(&a, &b)| sky_distance(a, b))
                .fold(0.0, f64::max);
            if worst > ITERTOL {
                checks.fail(
                    &case,
                    &format!(
                        "sky positions given by the new header are wrong by up to {:e} pixels",
                        worst * CDELT[1] / 3.0e-4
                    ),
                );
            }
        }
        if !supplied {
            let worst = checks.round_trip(&case, &fs2, SIZE, 0.0);
            if worst > FITTOL {
                checks.fail(
                    &case,
                    &format!(
                        "the AP and BP coefficients in the new header are wrong by up to \
                         {worst:e} pixels"
                    ),
                );
            }
        }
    }
    checks.finish();
}

/// The `AP` and `BP` coefficients that a write fits to a distortion must be
/// accurate over the whole image, however strong the distortion is, or be left
/// out.
#[test]
fn strong() {
    const SIZE: usize = 256;
    let mut checks = Checks::default();
    let mut nfound = 0;
    let mut nscale = 0;
    for scale in 2..=30 {
        let case = format!("a distortion {scale} times larger, after a write");
        let mut fc = cubic_header([128.0; 2], false, f64::from(scale), Some([SIZE; 2]));
        fc.set_sip_replace(SipReplace::Iterate);
        let Some(fs) = checks.read(&case, &mut fc) else {
            continue;
        };
        let Some(mut fc) = checks.write(&case, &fs, SIZE, 17, &[]) else {
            continue;
        };
        nscale += 1;
        fc.set_sip_replace(SipReplace::No);
        let found = has_card(&mut fc, "AP_ORDER");
        let fs = checks.read(&case, &mut fc);
        if let (Some(fs), true) = (fs, found) {
            nfound += 1;
            let worst = checks.round_trip(&case, &fs, SIZE, 0.0);
            if worst > EDGETOL {
                checks.fail(
                    &case,
                    &format!("AP and BP are wrong by up to {worst:e} pixels"),
                );
            }
        }
    }
    if nfound == 0 || nfound == nscale {
        checks.fail(
            "strong distortions",
            &format!("{nfound} of {nscale} headers have AP and BP, but only some of them should"),
        );
    }
    checks.finish();
}

/// The number of coefficients that the PolyMap in a Mapping has for the inverse
/// transformation, or `None` if there is no PolyMap.
fn inverse_terms(map: &dyn Mapping) -> Option<usize> {
    let any = map.as_any();
    if let Some(polymap) = any.downcast_ref::<PolyMap>() {
        Some(polymap.coeffs(false).len())
    } else if let Some(cmpmap) = any.downcast_ref::<CmpMap>() {
        let (parts, _) = cmpmap.decompose();
        inverse_terms(parts.map1).or_else(|| inverse_terms(parts.map2))
    } else {
        None
    }
}

/// How the inverse transformation is found. A polynomial is fitted if
/// SipReplace is positive, the image is large enough and the fit is good.
/// Otherwise, the inverse is found by iteration, and must then be exact for any
/// position, since nothing is known about which positions will be used.
#[test]
fn method() {
    // SipReplace, the image size, the first dimension of the image if it is
    // compressed, the factor by which to multiply the distortion, and whether a
    // polynomial is fitted.
    let size = Some([256, 256]);
    let cases = [
        (1, size, None, 1.0, true),
        (5, size, None, 1.0, true),
        (-1, size, None, 1.0, false),
        (-5, size, None, 1.0, false),
        (0, size, None, 1.0, false),
        (1, None, None, 1.0, false),
        (1, Some([1, 1]), None, 1.0, false),
        (1, Some([256, 1]), None, 1.0, false),
        (1, Some([24, 256]), None, 1.0, false),
        // NAXIS1 and NAXIS2 are the size of the table that holds a compressed
        // image.
        (1, Some([120, 256]), Some(256), 1.0, true),
        (1, Some([8, 256]), Some(256), 1.0, true),
        // No polynomial is accurate enough for a distortion as strong as this.
        (1, size, None, 10.0, false),
    ];
    let mut checks = Checks::default();
    for (replace, naxis, znaxis1, scale, fitted) in cases {
        let case = format!(
            "SipReplace = {replace} for an image of {naxis:?}, compressed {znaxis1:?}, with a \
             distortion {scale} times larger"
        );
        let mut fc = cubic_header([128.0; 2], false, scale, naxis);
        if let (Some(znaxis1), Some([_, naxis2])) = (znaxis1, naxis) {
            put(&mut fc, "ZIMAGE  = T");
            put(&mut fc, "ZNAXIS  = 2");
            put(&mut fc, &format!("ZNAXIS1 = {znaxis1}"));
            put(&mut fc, &format!("ZNAXIS2 = {naxis2}"));
            fc.clear_card().unwrap();
        }
        fc.set_sip_replace(replace.into());
        let Some(fs) = checks.read(&case, &mut fc) else {
            continue;
        };
        let map = fs.mapping(FrameRef::Base, FrameRef::Current).unwrap();
        let nterm = inverse_terms(map.as_ref());
        if nterm.is_none_or(|n| (n > 0) != fitted) {
            checks.fail(
                &case,
                &format!("the PolyMap has {nterm:?} coefficients for its inverse"),
            );
        }
        for (place, margin, tol) in [
            ("in the image", 0.0, FITTOL),
            ("near the edge of the image", 25.6, EDGETOL),
        ] {
            let worst = checks.round_trip(&case, &fs, 256, margin);
            if worst > if fitted { tol } else { ITERTOL } {
                checks.fail(
                    &case,
                    &format!("pixel positions {place} are wrong by up to {worst:e} pixels"),
                );
            }
        }
    }
    checks.finish();
}

/// The header that a write creates must give the original positions if the
/// polynomials are unusual. A constant term moves the position that has the
/// CRVAL coordinates away from the reference pixel, and a coefficient of -1 for
/// the main term of a polynomial removes the linear term, so that the inverse is
/// undefined at the reference pixel.
#[test]
fn written() {
    let constant = [(A, 0, 0, 5.0), (A, 2, 0, 1.0e-4), (B, 0, 0, -3.0)];
    let mut supplied = constant.to_vec();
    supplied.extend([(Ap, 0, 0, -4.9975), (Bp, 0, 0, 3.0)]);
    let cases = [
        (constant.to_vec(), 1, Some(FITTOL)),
        // The same, with an inverse that is used as supplied.
        (supplied, 0, None),
        (
            vec![
                (A, 1, 0, -1.0),
                (A, 0, 2, 1.0e-4),
                (B, 0, 1, -1.0),
                (B, 2, 0, 1.0e-4),
            ],
            1,
            None,
        ),
    ];
    let mut checks = Checks::default();
    for (sip, replace, invtol) in cases {
        let case = describe(&sip);
        let mut fc = header(&sip, None);
        fc.set_sip_replace(replace.into());
        let Some(fs) = checks.read(&case, &mut fc) else {
            continue;
        };
        checks.forward(&case, &fs, &sip, TOL, invtol);
        let case = format!("{case}, after a write");
        let Some(mut fc) = checks.write(&case, &fs, NPIX, 17, &[]) else {
            continue;
        };
        if let Some(fs) = checks.read(&case, &mut fc) {
            checks.forward(&case, &fs, &sip, MATTOL, invtol);
        }
    }
    checks.finish();
}

/// The coefficients that are of second order or higher. The others change the
/// reference pixel and the matrix in a header that is written, so there are no
/// SIP keywords for them.
fn high_order(sip: &[Coeff]) -> Vec<Coeff> {
    sip.iter().copied().filter(|c| c.1 + c.2 > 1).collect()
}

/// The constant and linear terms of `A` and `B` are not allowed in a SIP header,
/// so a write must move them into CRPIX and the matrix. If the header has its
/// own inverse, and it is used, `AP` and `BP` must change to match. The inverses
/// here are not close to the inverse of `A` and `B`, so that the test fails if
/// the header has anything other than an equivalent of the original polynomial.
#[test]
fn linear() {
    let sips: [&[Coeff]; 3] = [
        &[
            (A, 0, 0, 5.0),
            (A, 2, 0, 1.0e-4),
            (B, 0, 0, -3.0),
            (Ap, 0, 0, -4.0),
            (Bp, 1, 2, 2.0e-6),
        ],
        &[
            (A, 1, 0, 1.0e-2),
            (A, 0, 1, -2.0e-2),
            (B, 1, 0, 3.0e-2),
            (B, 0, 2, 1.0e-4),
            (Ap, 3, 1, 1.0e-8),
            (Bp, 0, 2, -1.0e-4),
        ],
        &[
            (A, 0, 0, 2.0),
            (A, 0, 1, 1.0e-2),
            (A, 1, 2, 1.0e-6),
            (B, 0, 1, -3.0e-2),
            (B, 1, 1, 1.0e-4),
            (Ap, 1, 0, 1.0e-2),
            (Ap, 2, 2, -1.0e-8),
            (Bp, 1, 1, -2.0e-4),
        ],
    ];
    let mut checks = Checks::default();
    for sip in sips {
        let case = format!("{}, after a write", describe(sip));
        let mut fc = header(sip, None);
        fc.set_sip_replace(SipReplace::No);
        let Some(fs) = checks.read(&case, &mut fc) else {
            continue;
        };
        let Some(mut fc) = checks.write(&case, &fs, NPIX, 17, &[]) else {
            continue;
        };
        for keyword in ["A_0_0", "A_1_0", "A_0_1", "B_0_0", "B_1_0", "B_0_1"] {
            if has_card(&mut fc, keyword) {
                checks.fail(&case, &format!("the header has an {keyword}"));
            }
        }
        fc.set_sip_replace(SipReplace::No);
        if let Some(fs) = checks.read(&case, &mut fc) {
            checks.forward(&case, &fs, sip, MATTOL, None);
            checks.inverse(&case, &fs, sip, MATTOL, None);
        }
    }
    checks.finish();
}

/// A header to read and write again, for [`orders`].
#[derive(Default)]
struct OrderCase {
    /// The coefficients in the primary description.
    sip: &'static [Coeff],
    /// Those in alternate description "A".
    alt: &'static [Coeff],
    /// The orders in an old header that is written over, if there is one.
    old: Option<i32>,
}

/// The keywords that give the orders of the polynomials, in other headers that
/// have been written.
#[test]
fn orders() {
    let cases = [
        OrderCase {
            sip: &[(A, 1, 0, 1.0e-2), (B, 0, 2, 1.0e-4)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 0, 2, 1.0e-4), (B, 0, 1, 1.0e-2)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 1, 0, 1.0e-2), (B, 0, 1, -0.7e-2)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 0, 0, 1.0e-4), (B, 0, 2, 1.0e-4)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 0, 0, 1.0e-4)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 3, 0, 1.0e-6)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 3, 0, 1.0e-6), (B, 0, 2, 1.0e-4)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 2, 0, 1.0e-4)],
            old: Some(5),
            ..Default::default()
        },
        OrderCase {
            alt: &[(A, 2, 0, 1.0e-4)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 3, 0, 1.0e-6), (B, 0, 3, 1.0e-6)],
            alt: &[(A, 2, 0, 1.0e-4)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 2, 0, 1.0e-4), (B, 0, 3, 1.0e-6)],
            alt: &[(A, 3, 0, 1.0e-6), (B, 0, 2, 1.0e-4)],
            ..Default::default()
        },
    ];
    let mut checks = Checks::default();
    for OrderCase { sip, alt, old } in cases {
        let mut case = format!("{}, after a write", describe(sip));
        if old.is_some() {
            case += " over an old header";
        }
        if !alt.is_empty() {
            case += &format!(", with an alternate description that has {}", describe(alt));
        }

        let mut fc = header(sip, (!alt.is_empty()).then_some(alt));
        let Some(fs) = checks.read(&case, &mut fc) else {
            continue;
        };
        let old: Vec<String> = old
            .iter()
            .flat_map(|n| [format!("A_ORDER = {n}"), format!("B_ORDER = {n}")])
            .collect();
        let Some(mut fc) = checks.write(&case, &fs, NPIX, 15, &old) else {
            continue;
        };
        checks.orders(&case, &mut fc, &high_order(sip), &high_order(alt));
        fc.clear_card().unwrap();
        let Some(fs) = checks.read(&case, &mut fc) else {
            continue;
        };
        checks.forward(&case, &fs, sip, ITERTOL, Some(FITTOL));
        if !alt.is_empty() {
            match ident_mapping(&fs, "A") {
                Some(map) => checks.forward(&case, map.as_ref(), alt, ITERTOL, Some(FITTOL)),
                None => checks.fail(&case, "there is no Frame for the alternate description"),
            }
        }
    }
    checks.finish();
}
