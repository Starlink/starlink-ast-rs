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
use starlink_ast::fitschan::{Encoding, FitsChan};
use starlink_ast::frames::{FrameRef, FrameSet};
use starlink_ast::mappings::{DynMapping, Mapping};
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
/// finds itself, by fitting a polynomial or by iteration. This includes every
/// position in a header that has been written, since the reference pixel is
/// found from the inverse.
const FITTOL: f64 = 1.0e-3;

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

    /// Write a FrameSet to a FitsChan that asks for a SIP distortion. Returns
    /// `None`, having recorded a failure, if it is not written.
    fn write(&mut self, case: &str, fs: &FrameSet, old: &[String]) -> Option<FitsChan> {
        let mut fc = FitsChan::new().unwrap();
        fc.set_encoding(Encoding::FitsWcs);
        fc.set_sip_ok(true);
        put(&mut fc, &format!("NAXIS1  = {NPIX}"));
        put(&mut fc, &format!("NAXIS2  = {NPIX}"));
        for card in old {
            put(&mut fc, card);
        }
        match fc.write(&AnyObject::FrameSet(fs.clone())) {
            Ok(1) => return Some(fc),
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
    /// applies the `AP` and `BP` polynomials of a header. If `fwdtol` is given,
    /// the forward transformation must also give the original sky positions for
    /// the pixel positions that the polynomials give, to within that many
    /// pixels.
    fn inverse(&mut self, case: &str, map: &dyn Mapping, sip: &[Coeff], fwdtol: Option<f64>) {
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
        if worst > TOL {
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
        if let Some(mut fc) = checks.write(&case, &fs, &[]) {
            checks.orders(&case, &mut fc, &sip, &[]);
            fc.clear_card().unwrap();
            if let Some(fs) = checks.read(&case, &mut fc) {
                checks.forward(&case, &fs, &sip, FITTOL, Some(FITTOL));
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
/// used as they are if SipReplace is false, and the direction that has no
/// coefficients is then undefined. By default, a header that has polynomials
/// only for the inverse direction is given a forward transformation that is
/// fitted to them.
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
            fc.set_sip_replace(false);
            let Some(fs) = checks.read(&case, &mut fc) else {
                continue;
            };
            checks.inverse(&case, &fs, &sip, None);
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
        let case = format!("{} with a fitted forward transformation", describe(&sip));
        if let Some(fs) = checks.read(&case, &mut header(&sip, None)) {
            checks.inverse(&case, &fs, &sip, Some(FITTOL));
        }
    }

    // The inverse of a header that has none is found by iteration.
    for mask in 1..16 {
        let sip = quadratics([A, B], mask);
        let case = format!("{} and no inverse", describe(&sip));
        let mut fc = header(&sip, None);
        fc.set_sip_replace(false);
        if let Some(fs) = checks.read(&case, &mut fc) {
            checks.forward(&case, &fs, &sip, TOL, Some(FITTOL));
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
    /// The coefficients only change the reference pixel and the matrix, so they
    /// are not in the new header.
    linear: bool,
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
            linear: true,
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 0, 0, 1.0e-4), (B, 0, 2, 1.0e-4)],
            ..Default::default()
        },
        OrderCase {
            sip: &[(A, 0, 0, 1.0e-4)],
            linear: true,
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
    for OrderCase {
        sip,
        alt,
        old,
        linear,
    } in cases
    {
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
        let Some(mut fc) = checks.write(&case, &fs, &old) else {
            continue;
        };
        checks.orders(&case, &mut fc, if linear { &[] } else { sip }, alt);
        fc.clear_card().unwrap();
        let Some(fs) = checks.read(&case, &mut fc) else {
            continue;
        };
        checks.forward(&case, &fs, sip, FITTOL, Some(FITTOL));
        if !alt.is_empty() {
            match ident_mapping(&fs, "A") {
                Some(map) => checks.forward(&case, map.as_ref(), alt, FITTOL, Some(FITTOL)),
                None => checks.fail(&case, "there is no Frame for the alternate description"),
            }
        }
    }
    checks.finish();
}
