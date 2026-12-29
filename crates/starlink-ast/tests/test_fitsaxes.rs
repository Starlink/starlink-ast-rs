// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A FITS-WCS header gives the right world coordinates, whatever the number,
//! order and units of the axes.
//!
//! A FITS-WCS header has as many pixel axes as world axes. A FrameSet may have
//! fewer: an image of a slit has two pixel axes and three world axes, and any
//! pixel axis may feed any number of the world axes. The tests create FrameSets
//! of this and other kinds, write each one to a FITS-WCS header, read the
//! header back, and check that this gives the world coordinates that the
//! original FrameSet gives, at positions spread over the array. They also check
//! that the world coordinates give the original positions. In some cases, the
//! values of keywords in the header are checked too, and some FrameSets must
//! not be written.
//!
//! The last two tests check the positions given by the header of an image with
//! a CAR projection that has a distant reference pixel, and so has to be moved
//! into the valid range of longitude, and of an image of the whole sky, which
//! must not be moved even if the header does not give its size.
//!
//! C ancestor: `reference/starlink-ast/ast_tester/testfitsaxes.c`, whose
//! functions are the tests here, without the prefix `test`. The names of the
//! cases and the tolerances are those of the C.
//!
//! Divergences from the C:
//!
//! - The C program takes the name of a directory in which to save the headers,
//!   their look-up tables and the world coordinates they should give, for
//!   `wcsdiff.py` to compare with wcslib. The tests here save nothing.
//! - An error reported by the library is a failure of the case in which it
//!   happens. The C program counts most of them once, when it ends.
//! - Where only the cards of a header are checked, the C program accepts a
//!   FrameSet that is not written. Here that is a failure.
//! - Attributes are set by typed setters rather than by strings.

use ndarray::Array2;
use starlink_ast::AnyObject;
use starlink_ast::channel::Channel;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::fitschan::{Encoding, FitsChan};
use starlink_ast::frames::{
    BasicFrameBuilder, CmpFrame, DynFrame, Frame, FrameRef, FrameSearch, FrameSet, SkyFrame,
    SkySystem, SpecFrame, SpecSystem, StdOfRest, pick_axes,
};
use starlink_ast::mappings::{
    DynMapping, Mapping, MathMap, MatrixMap, PermMap, PolyMap, PolyTerm, ShiftMap, SwitchMap,
    WinMap,
};
use std::f64::consts::PI;
use std::path::Path;

/// The number of positions at which each FrameSet is checked.
const NPOS: usize = 24;

/// The largest acceptable error in a world coordinate value, as a fraction of
/// the range of values in the array. A CRPIX value is written to the nearest
/// millionth of a pixel, and most arrays have at least 30 pixels on an axis.
const TOL: f64 = 1.0e-7;

/// The same for a look-up table, which is accurate to about a tenth of a
/// pixel.
const TABTOL: f64 = 4.0e-3;

/// The largest acceptable error in a pixel position found from the world
/// coordinates, in pixels.
const PIXTOL: f64 = 1.0e-4;

/// The same for a look-up table.
const TABPIXTOL: f64 = 1.0;

/// The value of [`TOL`] for the CSC projection. It is defined by one
/// polynomial for each direction, and they are not exactly the inverse of each
/// other.
const CSCTOL: f64 = 1.0e-3;

/// The value of [`PIXTOL`] for the CSC projection.
const CSCPIXTOL: f64 = 0.1;

/// The rounding error allowed in a celestial position, in radians.
const SKYERR: f64 = 1.0e-12;

/// The rounding error allowed in any other value, as a fraction of the value.
const ROUNDERR: f64 = 1.0e-14;

/// The result of a step in a test. The error describes why it failed.
type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

// --------------------------------------------------------------------------
// Numbers and cards
// --------------------------------------------------------------------------

/// A number with 15 significant digits.
fn sig15(value: f64) -> String {
    format!("{value:.14E}")
}

/// A number with 17 significant digits, which gives the same value when read.
fn sig17(value: f64) -> String {
    format!("{value:.16E}")
}

/// A number with one significant digit and a signed exponent of at least two
/// digits, for the name of a case.
fn sig1(value: f64) -> String {
    let text = format!("{value:.0E}");
    let (digit, exponent) = text.split_once('E').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    format!("{digit}E{exponent:+03}")
}

/// The remainder of `value` divided by 360, in the range -180 to 180.
fn within_a_turn(value: f64) -> f64 {
    value - 360.0 * (value / 360.0).round_ties_even()
}

/// A FitsChan that holds a list of cards, with the first card current.
fn fitschan<S: AsRef<str>>(cards: &[S]) -> Outcome<FitsChan> {
    let mut fc = FitsChan::new()?;
    for card in cards {
        fc.put_fits(card.as_ref(), false)?;
    }
    fc.clear_card()?;
    Ok(fc)
}

/// Read a FrameSet from a FitsChan.
fn read(fc: &mut FitsChan) -> Outcome<FrameSet> {
    match fc.read() {
        Ok(Some(AnyObject::FrameSet(fs))) => Ok(fs),
        Ok(other) => Err(format!("the header cannot be read: it gives {other:?}").into()),
        Err(e) => Err(format!("the header cannot be read: {e}").into()),
    }
}

/// Read a FrameSet from a list of cards.
fn read_cards<S: AsRef<str>>(cards: &[S]) -> Outcome<FrameSet> {
    read(&mut fitschan(cards)?)
}

/// The text of a fixture.
fn fixture(name: &str) -> Outcome<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(&path)
        .map_err(|e| format!("the file {} cannot be read: {e}", path.display()).into())
}

// --------------------------------------------------------------------------
// FrameSets
// --------------------------------------------------------------------------

/// The Mapping from pixel to world coordinates.
fn mapping(fs: &FrameSet) -> Outcome<DynMapping> {
    Ok(fs.mapping(FrameRef::Base, FrameRef::Current)?)
}

/// A FrameSet in which `map` goes from pixel coordinates to `frame`.
fn frameset(map: DynMapping, frame: DynFrame) -> Outcome<FrameSet> {
    let grid = BasicFrameBuilder::new(map.nin()).domain("GRID").build()?;
    let mut fs = FrameSet::new(Box::new(grid));
    fs.add_frame(FrameRef::Base, map, frame)?;
    Ok(fs)
}

/// Create an array with `nax` axes from one that has more or fewer. Axis
/// `source[j]` of the new array (one based) is used as axis `j` of the original
/// array (zero based). If that is zero, the original array is at position
/// `pixel[j]` on the axis. An axis of the new array that is not used has no
/// effect on the world coordinates.
fn slice(fs: &FrameSet, nax: usize, source: &[usize], pixel: &[f64]) -> Outcome<FrameSet> {
    let nin = fs.nin();
    let mut inperm = vec![-1; nax];
    let mut outperm = vec![0; nin];
    for j in (0..nin).rev() {
        if source[j] > 0 {
            outperm[j] = i64::try_from(source[j])?;
            inperm[source[j] - 1] = i64::try_from(j + 1)?;
        } else {
            outperm[j] = -i64::try_from(j + 1)?;
        }
    }
    let perm: DynMapping = Box::new(PermMap::new(&inperm, &outperm, pixel)?);
    frameset(Box::new(perm.then(mapping(fs)?)?), fs.current().snapshot())
}

/// The dimensions of an array created by [`slice`] from one with dimensions
/// `full`. An axis that is not used has a single pixel.
fn slice_dim(nax: usize, source: &[usize], full: &[i32]) -> Vec<i32> {
    let mut dim = vec![1; nax];
    for (&axis, &length) in source.iter().zip(full) {
        if axis > 0 {
            dim[axis - 1] = length;
        }
    }
    dim
}

/// A cube with celestial axes, a spectral axis and (if `nax` is 4) an axis for
/// the Stokes parameters. If `tilted` is true, the celestial axes
/// are rotated and the spectral axis also varies along the first two pixel
/// axes.
fn cube(
    nax: usize,
    tilted: bool,
    ctype: &str,
    cunit: &str,
    crval: f64,
    cdelt: f64,
) -> Outcome<FrameSet> {
    let mut cards = vec![
        "CTYPE1  = 'RA---TAN'".into(),
        "CTYPE2  = 'DEC--TAN'".into(),
        format!("CTYPE3  = '{ctype}'"),
        format!("CUNIT3  = '{cunit}'"),
        "CRPIX1  = 20.5".into(),
        "CRPIX2  = 15.5".into(),
        "CRPIX3  = 5.0".into(),
        "CRVAL1  = 150.125".into(),
        "CRVAL2  = 32.25".into(),
        format!("CRVAL3  = {}", sig15(crval)),
        "CDELT1  = -5.0E-5".into(),
        "CDELT2  = 5.0E-5".into(),
        format!("CDELT3  = {}", sig15(cdelt)),
    ];
    if tilted {
        cards.extend([
            "PC1_1   = 0.8".into(),
            "PC1_2   = -0.6".into(),
            "PC2_1   = 0.6".into(),
            "PC2_2   = 0.8".into(),
            "PC3_1   = 0.5".into(),
            "PC3_2   = 0.25".into(),
        ]);
    }
    if nax == 4 {
        cards.extend([
            "CTYPE4  = 'STOKES'".into(),
            "CRPIX4  = 1.0".into(),
            "CRVAL4  = 1.0".into(),
            "CDELT4  = 1.0".into(),
        ]);
    }
    cards.extend([
        "RADESYS = 'ICRS'".into(),
        "SPECSYS = 'BARYCENT'".into(),
        "RESTFRQ = 1.420405752E+09".into(),
    ]);
    read_cards(&cards)
}

/// The SpecFrame that `frame` is, or that is a component of it.
fn spec_frame(frame: &mut dyn Frame) -> &mut SpecFrame {
    if !frame.as_any().is::<CmpFrame>() {
        return frame
            .as_any_mut()
            .downcast_mut()
            .expect("there is a spectral axis");
    }
    let cmp: &mut CmpFrame = frame.as_any_mut().downcast_mut().unwrap();
    if cmp.frame1().as_any().is::<SpecFrame>() {
        spec_frame(cmp.frame1_mut())
    } else {
        spec_frame(cmp.frame2_mut())
    }
}

/// Change the system of a FrameSet whose current Frame is a SpecFrame, or has
/// one as a component.
fn set_spec_system(fs: &mut FrameSet, system: SpecSystem) -> Outcome<()> {
    Ok(fs.with_integrity(|frame| spec_frame(frame).set_system(system))?)
}

/// Change the system of a FrameSet whose current Frame is a SkyFrame.
fn set_sky_system(fs: &mut FrameSet, system: SkySystem) -> Outcome<()> {
    Ok(fs.with_integrity(|frame| {
        let sky: &mut SkyFrame = frame
            .as_any_mut()
            .downcast_mut()
            .expect("the image has two celestial axes");
        sky.set_system(system);
        Ok(())
    })?)
}

/// A SpecFrame that describes frequency in hertz in the given standard of rest.
fn frequency(std_of_rest: StdOfRest) -> Outcome<SpecFrame> {
    let mut frame = SpecFrame::new(SpecSystem::Freq);
    frame.set_unit(1, "Hz")?;
    frame.set_std_of_rest(std_of_rest)?;
    Ok(frame)
}

/// A Frame with one axis, whose Domain and Symbol are `name`.
fn simple_axis(name: &str, unit: &str) -> Outcome<DynFrame> {
    let mut frame = BasicFrameBuilder::new(1).domain(name).symbol(1, name);
    if !unit.is_empty() {
        frame = frame.unit(1, unit);
    }
    Ok(Box::new(frame.build()?))
}

/// A quadratic function of one variable.
fn quadratic(c0: f64, c1: f64, c2: f64) -> Outcome<DynMapping> {
    let terms = [(c0, 0), (c1, 1), (c2, 2)].map(|(coeff, power)| PolyTerm {
        coeff,
        powers: vec![power],
        out_axis: 1,
    });
    let mut map = PolyMap::new(1, 1, &terms, None)?;
    map.set_iter_inverse(true)?;
    map.set_niter_inverse(20);
    map.set_tol_inverse(1.0e-12)?;
    Ok(Box::new(map))
}

/// A Mapping that is linear on one axis, and gives `out` at the positions `at`.
fn window(at: [f64; 2], out: [f64; 2]) -> Outcome<DynMapping> {
    Ok(Box::new(WinMap::from_corners(
        &at[..1],
        &at[1..],
        &out[..1],
        &out[1..],
    )?))
}

// --------------------------------------------------------------------------
// Checks
// --------------------------------------------------------------------------

/// `NPOS` positions in the box with the given bounds, by axis: its two
/// corners, the point nearest to zero, its center, and then a Halton sequence.
/// They are those of `oracle_sample_points` in `ast_tester/transform_oracle.h`.
fn sample_points(lo: &[f64], hi: &[f64]) -> Vec<Vec<f64>> {
    let halton = |mut index: u32, base: u32| {
        let (mut f, mut r) = (1.0, 0.0);
        while index > 0 {
            f /= f64::from(base);
            r += f * f64::from(index % base);
            index /= base;
        }
        r
    };
    let mut points = Vec::new();
    for ((&lo, &hi), base) in lo.iter().zip(hi).zip([2, 3, 5, 7]) {
        let mut axis = vec![lo, hi, 0.0_f64.clamp(lo, hi), 0.5 * (lo + hi)];
        let mut index = 0;
        axis.resize_with(NPOS, || {
            index += 1;
            lo + halton(index, base) * (hi - lo)
        });
        points.push(axis);
    }
    points
}

/// The rounding error to allow in the values on an axis, none of which are
/// larger than `value`. A velocity is found from the ratio of two frequencies,
/// so its error depends on the speed of light.
fn rounding(frame: &dyn Frame, axis: usize, value: f64) -> Outcome<f64> {
    let least = match frame.primary_frame(axis - 1).0.domain() {
        "SKY" => return Ok(SKYERR),
        "SPECTRUM" => match frame.unit(axis)?.as_str() {
            "" => 1.0,
            "m/s" => 3.0e8,
            "km/s" => 3.0e5,
            _ => 0.0,
        },
        _ => 0.0,
    };
    Ok(ROUNDERR * (value + least))
}

/// Write a FrameSet that describes an array with the given dimensions to a
/// FITS-WCS header. A negative dimension is not included in the header, so that
/// the length of the axis is not known. If a dimension is zero, the array has
/// only the axes before that one: the header gives the number of them as the
/// value of NAXIS, and has no NAXISi keywords for the others. A look-up table is
/// only used if `table` is true. Return `None` if the FrameSet is not written.
fn write_header(fs: &FrameSet, dim: &[i32], table: bool) -> Outcome<Option<FitsChan>> {
    let mut fc = FitsChan::new()?;
    fc.set_encoding(Encoding::FitsWcs);
    fc.set_tab_ok(i32::from(table));
    let nin = fs.nin();
    let naxis = dim[..nin].iter().take_while(|&&d| d != 0).count();
    if naxis < nin {
        fc.put_fits(&format!("NAXIS   = {naxis}"), false)?;
    }
    for (i, &d) in dim[..naxis].iter().enumerate() {
        if d > 0 {
            fc.put_fits(&format!("NAXIS{}  = {d}", i + 1), false)?;
        }
    }
    let written = fc
        .write(&AnyObject::FrameSet(fs.clone()))
        .map_err(|e| format!("writing the FrameSet reported an error: {e}"))?;
    Ok((written > 0).then_some(fc))
}

/// The cases of one test and the failures found in them.
#[derive(Default)]
struct Checks {
    /// The name of the current case.
    case: String,
    ncase: usize,
    nfailed: usize,
    failures: Vec<String>,
}

impl Checks {
    /// Run one case. An error that it returns is a failure of the case.
    fn case(&mut self, name: &str, body: impl FnOnce(&mut Self) -> Outcome<()>) {
        self.case = name.into();
        self.ncase += 1;
        let before = self.failures.len();
        if let Err(e) = body(self) {
            self.fail(&e.to_string());
        }
        if self.failures.len() > before {
            self.nfailed += 1;
        }
    }

    /// Record a failure in the current case.
    fn fail(&mut self, message: &str) {
        self.failures.push(format!("{}: {message}", self.case));
    }

    /// Panic if any case failed, with a list of all the failures.
    fn finish(self) {
        assert!(self.ncase > 0, "there are no cases");
        assert!(
            self.failures.is_empty(),
            "{} of {} cases failed:\n{}",
            self.nfailed,
            self.ncase,
            self.failures.join("\n")
        );
    }

    /// Write a FrameSet that describes an array with the given dimensions to a
    /// FITS-WCS header, read it back, and check that it gives the original
    /// world coordinates, and that they give the original pixel positions. The
    /// header may have the axes in a different order. Any pixel axis that the
    /// FrameSet does not have is given the value one. A look-up table is only
    /// used if `table` is true. The largest acceptable error in a world
    /// coordinate is `tol` times the range of values on the axis, and in a
    /// pixel position it is `pixtol`.
    fn check_write(
        &mut self,
        fs: &FrameSet,
        dim: &[i32],
        table: bool,
        tol: f64,
        pixtol: f64,
    ) -> Outcome<()> {
        let (nin, nout) = (fs.nin(), fs.nout());
        let Some(mut fc) = write_header(fs, dim, table)? else {
            self.fail("the FrameSet was not written");
            return Ok(());
        };

        // Read the header, together with any tables. Reading removes the
        // cards.
        self.check_codes(&mut fc, nout)?;
        if let Some(tables) = fc.get_tables() {
            fc.put_tables(&tables)?;
        }
        fc.clear_card()?;
        let fs2 = read(&mut fc).map_err(|e| format!("after the FrameSet was written, {e}"))?;
        if (fs2.nin(), fs2.nout()) != (nout, nout) {
            self.fail(&format!(
                "the header written has {} pixel axes and {} world axes",
                fs2.nin(),
                fs2.nout()
            ));
            return Ok(());
        }

        // Find the original world coordinates at a set of positions, and put
        // them into the coordinate system and axis order that the header
        // describes.
        let hi: Vec<f64> = (0..nout)
            .map(|i| match dim[..nin].get(i) {
                Some(&d) if d != 0 => f64::from(d.abs()),
                _ => 1.0,
            })
            .collect();
        let input = sample_points(&vec![1.0; nout], &hi);
        let columns: Vec<&[f64]> = input.iter().map(Vec::as_slice).collect();
        let world = fs.transform(&PointSet::from_columns(&columns[..nin])?, true)?;
        let mut frame = fs2.current().snapshot();
        let Some(cvt) = fs.current().snapshot().convert_to(frame.as_mut(), &[])? else {
            self.fail("the header describes a different coordinate system");
            return Ok(());
        };
        let want = cvt.transform(&world, true)?;

        // Compare them with the world coordinates found from the header, using
        // the Mapping as it was read and then after it has been simplified.
        let input = PointSet::from_columns(&columns)?;
        for (form, map) in [
            ("", mapping(&fs2)?),
            (" (simplified)", mapping(&fs2)?.simplify()?),
        ] {
            let got = map.transform(&input, true)?;
            for i in 0..nout {
                let (mut worst, mut big) = (0.0_f64, 0.0_f64);
                let (mut lo, mut hi) = (f64::MAX, -f64::MAX);
                for (&want, &got) in want.axis(i).iter().zip(got.axis(i)) {
                    // A position that is undefined in the FrameSet, such as one
                    // in the corner of a map of the whole sky, must also be
                    // undefined in the header.
                    if want == BAD_VALUE && got == BAD_VALUE {
                        continue;
                    }
                    let error = frame.ax_distance(i + 1, want, got)?.abs();
                    if error > worst || error.is_nan() {
                        worst = error;
                    }
                    lo = lo.min(want);
                    hi = hi.max(want);
                    big = big.max(want.abs());
                }
                let close = worst <= tol * (hi - lo) + rounding(frame.as_ref(), i + 1, big)?;
                if !close {
                    self.fail(&format!(
                        "the header{form} is wrong by {worst:.1e} on axis {}, which has a range \
                         of {:.1e}",
                        i + 1,
                        hi - lo
                    ));
                }
            }

            // The original world coordinates should give the original pixel
            // positions.
            if !map.has_inverse() {
                self.fail(&format!("the header{form} has no inverse"));
                continue;
            }
            let pixel = map.transform(&want, false)?;
            for i in 0..nout {
                let mut worst = 0.0_f64;
                for k in 0..NPOS {
                    if want.axis(0)[k] == BAD_VALUE {
                        continue;
                    }
                    let error = (pixel.axis(i)[k] - input.axis(i)[k]).abs();
                    if error > worst || error.is_nan() {
                        worst = error;
                    }
                }
                let close = worst <= pixtol;
                if !close {
                    self.fail(&format!(
                        "the inverse of the header{form} is wrong by {worst:.1e} pixels on axis {}",
                        i + 1
                    ));
                }
            }
        }
        Ok(())
    }

    /// Check that the algorithm code in every CTYPE keyword is one that the
    /// FITS-WCS standard defines. In a code such as "-F2W", the two letters
    /// must be different.
    fn check_codes(&mut self, fc: &mut FitsChan, nax: usize) -> Outcome<()> {
        for i in 1..=nax {
            let keyword = format!("CTYPE{i}");
            match fc.get_fits_s(Some(&keyword))? {
                None => self.fail(&format!("there is no {keyword} keyword")),
                Some(value) => {
                    if let [_, _, _, _, _, from, b'2', to] = value.as_bytes()
                        && from == to
                    {
                        self.fail(&format!("{keyword} has the value '{value}'"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Check that a FrameSet is not written.
    fn check_refused(&mut self, fs: &FrameSet, dim: &[i32]) -> Outcome<()> {
        if write_header(fs, dim, false)?.is_some() {
            self.fail("a header was written, which must be wrong");
        }
        Ok(())
    }

    /// Write a FrameSet to a FITS-WCS header, and check that the header has the
    /// values given by a list of cards. An element of the PC matrix may be
    /// missing if it has the default value.
    fn check_cards(
        &mut self,
        fs: &FrameSet,
        dim: &[i32],
        table: bool,
        want: &[&str],
    ) -> Outcome<()> {
        let Some(mut fc) = write_header(fs, dim, table)? else {
            self.fail("the FrameSet was not written, so its cards cannot be checked");
            return Ok(());
        };
        for card in want {
            let (name, target) = card.split_once('=').unwrap();
            let name = name.trim_end();
            fc.clear_card()?;
            if let Some((_, target)) = target.split_once('\'') {
                let target = target.split(['\'', ' ']).next().unwrap();
                let text = fc.get_fits_s(Some(name))?.unwrap_or_default();
                let value = text.split_whitespace().next().unwrap_or_default();
                if value != target {
                    self.fail(&format!("{name} is '{value}', but should be: {card}"));
                }
            } else {
                let target: f64 = target.trim().parse()?;
                let element = name.strip_prefix("PC").and_then(|n| n.split_once('_'));
                let value = match (fc.get_fits_f(Some(name))?, element) {
                    (Some(value), _) => value,
                    (None, Some((row, column))) => f64::from(u8::from(row == column)),
                    (None, None) => BAD_VALUE,
                };
                let close = (value - target).abs() <= 1.0e-6 * target.abs() + 1.0e-12;
                if !close {
                    self.fail(&format!("{name} is {value:E}, but should be: {card}"));
                }
            }
        }
        Ok(())
    }
}

// --------------------------------------------------------------------------
// Tests
// --------------------------------------------------------------------------

/// Slices through a cube, some of which have an axis with a single pixel. The
/// values on some world axes are constant, except for rounding errors.
#[test]
fn slices() {
    let spec = [
        ("WAVE", "m", 6.563e-7, 2.5e-10),
        ("WAVE", "m", 1.2e-10, 1.0e-13),
        ("FREQ", "Hz", 1.42e9, 1.0e4),
        ("ENER", "J", 3.02675e-19, -1.153e-22),
        ("VRAD", "m/s", 7000.0, 500.0),
    ];
    let slices: [(&str, usize, [usize; 4]); 14] = [
        ("cube", 3, [1, 2, 3, 0]),
        ("image", 2, [1, 2, 0, 0]),
        ("transposed-image", 2, [2, 1, 0, 0]),
        ("long-slit", 2, [1, 0, 2, 0]),
        ("long-slit-north", 2, [0, 2, 1, 0]),
        ("slit", 1, [1, 0, 0, 0]),
        ("slit-north", 1, [0, 1, 0, 0]),
        ("spectrum", 1, [0, 0, 1, 0]),
        ("image-unit3", 3, [1, 2, 0, 0]),
        ("image-unit2", 3, [1, 3, 0, 0]),
        ("image-unit1", 3, [2, 3, 0, 0]),
        ("slit-unit2", 2, [1, 0, 0, 0]),
        ("spectrum-unit1", 2, [0, 0, 2, 0]),
        ("long-slit-unit34", 4, [0, 2, 1, 0]),
    ];
    let cubedim = [40, 30, 50];
    let pixel = [7.123, 12.456, 1.0, 1.0];
    let mut checks = Checks::default();

    // Use each spectral axis in a cube with three axes, and the first one in a
    // cube with four.
    for (n, nax) in [(0, 3), (1, 3), (2, 3), (3, 3), (4, 3), (0, 4)] {
        let (ctype, cunit, crval, cdelt) = spec[n];
        for tilted in [false, true] {
            // Take each slice, with the world axes in the original order and
            // reversed.
            for (name, nslice, source) in slices {
                if nslice > nax {
                    continue;
                }
                for reversed in [false, true] {
                    let test = format!(
                        "{name}-{ctype}{n}-{nax}axes{}{}",
                        if tilted { "-tilted" } else { "" },
                        if reversed { "-reversed" } else { "" }
                    );
                    checks.case(&test, |c| {
                        let whole = cube(nax, tilted, ctype, cunit, crval, cdelt)?;
                        let mut fs = slice(&whole, nslice, &source, &pixel)?;
                        let dim = slice_dim(nslice, &source, &cubedim);
                        if reversed {
                            let perm: Vec<usize> = (1..=nax).rev().collect();
                            fs.perm_axes(&perm)?;
                        }
                        c.check_write(&fs, &dim, false, TOL, PIXTOL)
                    });
                }
            }
        }
    }
    checks.finish();
}

/// The headers of two slit spectrometers. Each describes three world axes, of
/// which two change along the slit and one along the spectrum.
#[test]
fn slits() {
    // UIST on the United Kingdom Infrared Telescope.
    let uist = [
        "CTYPE1  = 'WAVE    '",
        "CUNIT1  = 'um      '",
        "CTYPE2  = 'RA---TAN'",
        "CTYPE3  = 'DEC--TAN'",
        "CRVAL1  = 1.5225",
        "CDELT1  = -0.0002",
        "CRPIX1  = 512.5",
        "CRVAL2  = 145.7189803",
        "CDELT2  = 0.00003339",
        "CRPIX2  = 480.5",
        "CRVAL3  = 31.8414684",
        "CDELT3  = -0.00003339",
        "CRPIX3  = 480.5",
        "PC2_2   = -0.707107",
        "PC2_3   = -0.707107",
        "PC3_2   = 0.707107",
        "PC3_3   = -0.707107",
        "RADESYS = 'FK5     '",
        "EQUINOX = 2000.0",
    ];
    let uistdim = [1024, 1024];

    // ViSP on the Daniel K. Inouye Solar Telescope.
    let visp = [
        "CTYPE1  = 'DEC--TAN'",
        "CTYPE2  = 'AWAV    '",
        "CTYPE3  = 'RA---TAN'",
        "CUNIT2  = 'nm      '",
        "CRVAL1  = -11.84301419340401",
        "CDELT1  = 8.27777777777777E-06",
        "CRPIX1  = 1177.644487725673",
        "CRVAL2  = 630.2051",
        "CDELT2  = 0.00162511509639976",
        "CRPIX2  = -23.0",
        "CRVAL3  = 209.0605605703389",
        "CDELT3  = 1.48372329380796E-05",
        "CRPIX3  = 538.5158798322228",
        "PC1_1   = 0.8902837701898194",
        "PC1_3   = 0.771966600043408",
        "PC3_1   = 0.2400175993721449",
        "PC3_3   = -0.8915165773587704",
        "LONPOLE = 180.0",
        "RADESYS = 'ICRS    '",
    ];
    let vispdim = [2555, 976, 1];

    let source = [1, 2, 0];
    let pixel = [1.0, 1.0, 1.0];

    let mut checks = Checks::default();
    checks.case("uist", |c| {
        let fs = slice(&read_cards(&uist)?, 2, &source, &pixel)?;
        c.check_write(&fs, &uistdim, false, TOL, PIXTOL)
    });
    checks.case("visp", |c| {
        let fs = slice(&read_cards(&visp)?, 2, &source, &pixel)?;
        c.check_write(&fs, &vispdim, false, TOL, PIXTOL)
    });
    checks.case("visp-unit3", |c| {
        c.check_write(&read_cards(&visp)?, &vispdim, false, TOL, PIXTOL)
    });
    checks.finish();
}

/// The example files that describe an array with fewer pixel axes than world
/// axes. AST adds the missing pixel axes when it reads the header of a spectrum
/// that has WCSAXES = 3 and NAXIS = 1, so also check that FrameSet with only
/// the pixel axis that the spectrum has. In degen1.ast, the symbol of the
/// wavelength axis is a CTYPE value from a draft of FITS-WCS paper III. It is
/// replaced here by the standard value.
#[test]
fn examples() {
    let mut checks = Checks::default();
    checks.case("ifu", |c| {
        let fs = read(&mut FitsChan::from_header(&fixture("ifu.head")?)?)?;
        c.check_write(&fs, &[40, 20, 1], false, TOL, PIXTOL)
    });
    checks.case("degen1", |c| {
        let text = fixture("wcsconv/inputs/degen1.ast")?;
        let AnyObject::FrameSet(mut fs) = starlink_ast::from_native_string(&text)? else {
            return Err("the file does not hold a FrameSet".into());
        };
        fs.set_symbol(1, "WAVE")?;
        c.check_write(&fs, &[40, 20, 1], false, TOL, PIXTOL)
    });
    let dim = [1024, 1, 1];
    let spectrum = || {
        let text = fixture("wcsconv/inputs/degen-wcsaxes.head")?;
        read(&mut FitsChan::from_header(&text)?)
    };
    checks.case("degen-wcsaxes", |c| {
        c.check_write(&spectrum()?, &dim, false, TOL, PIXTOL)
    });
    checks.case("degen-wcsaxes-spectrum", |c| {
        let fs = spectrum()?;
        if fs.nin() != 3 {
            return Err(format!("the header gives {} pixel axes", fs.nin()).into());
        }
        let fs = slice(&fs, 1, &[1, 0, 0], &[1.0, 1.0, 1.0])?;
        c.check_write(&fs, &dim, false, TOL, PIXTOL)
    });
    checks.finish();
}

/// The way in which a header describes the axes. There are several headers that
/// give the right world coordinates for an array that has fewer pixel axes than
/// world axes. These should be the ones that are easiest to use.
#[test]
fn keywords() {
    // The wavelength varies across the sky, slowly and then rapidly.
    let tilted: &[&str] = &[
        "CTYPE1  = 'RA---TAN'",
        "CTYPE2  = 'DEC--TAN'",
        "CTYPE3  = 'WAVE    '",
        "CUNIT3  = 'nm      '",
        "CRPIX1  = 20.5",
        "CRPIX2  = 15.5",
        "CRPIX3  = 5.0",
        "CRVAL1  = 150.125",
        "CRVAL2  = 32.25",
        "CRVAL3  = 656.3",
        "CDELT1  = -5.0E-5",
        "CDELT2  = 5.0E-5",
        "CDELT3  = 0.25",
        "PC3_1   = 0.5",
        "PC3_2   = 0.25",
    ];
    let steep: &[&str] = &[
        "CTYPE1  = 'WAVE    '",
        "CTYPE2  = 'RA---TAN'",
        "CTYPE3  = 'DEC--TAN'",
        "CUNIT1  = 'nm      '",
        "CRPIX1  = 20.5",
        "CRPIX2  = 15.5",
        "CRPIX3  = 5.0",
        "CRVAL1  = 656.3",
        "CRVAL2  = 150.125",
        "CRVAL3  = 32.25",
        "CDELT1  = 0.25",
        "CDELT2  = -5.0E-5",
        "CDELT3  = 5.0E-5",
        "PC1_1   = 5.0",
        "PC1_2   = 2.5",
        "PC1_3   = 1.0",
        "PC2_1   = 1.0",
        "PC2_2   = 0.0",
        "PC3_2   = 1.0",
        "PC3_3   = 0.0",
    ];

    // The energy is in joules, so its values are very small. The position at
    // the middle pixel is equivalent to a tiny fraction of a pixel, so it should
    // be written as zero.
    let energy: &[&str] = &[
        "CTYPE1  = 'POS     '",
        "CTYPE2  = 'ENER    '",
        "CUNIT2  = 'J       '",
        "CRPIX1  = 20.0",
        "CRPIX2  = 1.0",
        "CRVAL1  = 1.0E-10",
        "CRVAL2  = 3.0E-19",
        "CDELT1  = 0.5",
        "CDELT2  = -1.0E-22",
    ];

    // No axis depends on more than one other.
    let plain: &[&str] = &[
        "CTYPE1  = 'RA---TAN'",
        "CTYPE2  = 'DEC--TAN'",
        "CTYPE3  = 'FREQ    '",
        "CUNIT3  = 'Hz      '",
        "CRPIX1  = 20.5",
        "CRPIX2  = 15.5",
        "CRPIX3  = 5.0",
        "CRVAL1  = 150.125",
        "CRVAL2  = 32.25",
        "CRVAL3  = 1.42E+09",
        "CDELT1  = -5.0E-5",
        "CDELT2  = 5.0E-5",
        "CDELT3  = 1.0E+04",
    ];

    // The first pixel axis is a slit that is ten degrees or so from north, and
    // is not quite perpendicular to the spectra. Refraction moves the spectra to
    // the east as the wavelength increases.
    let refraction: &[&str] = &[
        "CTYPE1  = 'RA---TAN'",
        "CTYPE2  = 'DEC--TAN'",
        "CTYPE3  = 'WAVE    '",
        "CUNIT3  = 'nm      '",
        "CRPIX1  = 20.5",
        "CRPIX2  = 15.5",
        "CRPIX3  = 5.0",
        "CRVAL1  = 150.125",
        "CRVAL2  = 32.25",
        "CRVAL3  = 656.3",
        "CDELT1  = -5.0E-5",
        "CDELT2  = 5.0E-5",
        "CDELT3  = 0.25",
        "PC1_1   = 0.1",
        "PC1_2   = 0.05",
        "PC1_3   = 1.0",
        "PC2_1   = 1.0",
        "PC2_2   = 0.0",
        "PC2_3   = -0.1",
        "PC3_1   = 0.5",
        "PC3_2   = 1.0",
        "PC3_3   = 0.0",
    ];

    // The wavelength and position are slightly tilted.
    let distance: &[&str] = &[
        "CTYPE1  = 'WAVE    '",
        "CTYPE2  = 'POS     '",
        "CTYPE3  = 'DIST    '",
        "CUNIT1  = 'um      '",
        "CRPIX1  = 20.0",
        "CRPIX2  = 15.0",
        "CRPIX3  = 1.0",
        "CRVAL1  = 1.5",
        "CRVAL2  = 0.0",
        "CRVAL3  = 1.0",
        "CDELT1  = 4.0E-4",
        "CDELT2  = 0.5",
        "CDELT3  = 100.0",
        "PC1_3   = 2.0E-5",
        "PC2_1   = 1.0E-4",
    ];

    // The name of each case, the cards of the original array, the number of
    // axes in the slice, the source of each axis, and the cards expected.
    type Array<'a> = (&'a str, &'a [&'a str], usize, &'a [usize], &'a [&'a str]);
    let arrays: [Array; 9] = [
        // Only the wavelength changes along this spectrum, so it should be the
        // first axis. No other world coordinate can be changed on its own
        // without changing the position in the spectrum.
        (
            "keys-spectrum",
            tilted,
            1,
            &[0, 0, 1],
            &[
                "CTYPE1  = 'WAVE    '",
                "CTYPE2  = 'RA---TAN'",
                "CTYPE3  = 'DEC--TAN'",
            ],
        ),
        (
            "keys-spectrum-unit13",
            tilted,
            3,
            &[0, 0, 2],
            &[
                "CTYPE1  = 'RA---TAN'",
                "CTYPE2  = 'WAVE    '",
                "CTYPE3  = 'DEC--TAN'",
            ],
        ),
        // A change in distance is exactly parallel to the first pixel axis of
        // this image, but is equivalent to much less than a millionth of a
        // pixel.
        (
            "keys-distance",
            distance,
            2,
            &[1, 2, 0],
            &[
                "CTYPE1  = 'WAVE    '",
                "CTYPE2  = 'POS     '",
                "CTYPE3  = 'DIST    '",
            ],
        ),
        // The position on the sky should not depend on the third pixel axis,
        // since the image does not have one.
        (
            "keys-image",
            steep,
            2,
            &[1, 2, 0],
            &[
                "CTYPE1  = 'RA---TAN'",
                "CTYPE2  = 'DEC--TAN'",
                "CTYPE3  = 'WAVE    '",
                "PC1_3   = 0.0",
                "PC2_3   = 0.0",
            ],
        ),
        // The size of a pixel on an axis with a constant value is arbitrary. It
        // should be simple, but the value must not be lost to rounding errors
        // when the value at pixel zero is found.
        (
            "keys-constant",
            plain,
            2,
            &[1, 2, 0],
            &[
                "CTYPE3  = 'FREQ    '",
                "CRPIX3  = 1.0",
                "CRVAL3  = 1.41996E+09",
                "CDELT3  = 1.0",
            ],
        ),
        (
            "keys-energy",
            energy,
            1,
            &[1, 0],
            &[
                "CTYPE2  = 'ENER    '",
                "CRPIX1  = 20.0",
                "CRPIX2  = 1.0",
                "CRVAL1  = 0.0",
                "CRVAL2  = 3.0E-19",
                "CDELT2  = 3.0E-19",
            ],
        ),
        // The pixel axis that is missing from the image of a slit is
        // perpendicular to the slit, with the same pixel size. Right ascension
        // increases to the left.
        (
            "keys-slit-east",
            plain,
            2,
            &[1, 0, 2],
            &[
                "CTYPE1  = 'RA---TAN'",
                "CTYPE3  = 'DEC--TAN'",
                "CDELT1  = -5.0E-5",
                "CDELT3  = 5.0E-5",
            ],
        ),
        (
            "keys-slit-north",
            plain,
            2,
            &[0, 1, 2],
            &[
                "CTYPE1  = 'DEC--TAN'",
                "CTYPE3  = 'RA---TAN'",
                "CDELT1  = 5.0E-5",
                "CDELT3  = -5.0E-5",
            ],
        ),
        (
            "keys-refraction",
            refraction,
            2,
            &[1, 2, 0],
            &[
                "CTYPE1  = 'DEC--TAN'",
                "CTYPE2  = 'WAVE    '",
                "CTYPE3  = 'RA---TAN'",
                "PC1_1   = 0.9950371902",
                "PC1_2   = 0.0",
                "PC1_3   = -0.09950371902",
            ],
        ),
    ];
    let full = [40, 30, 50];
    let pixel = [7.123, 12.456, 1.0];

    let mut checks = Checks::default();
    for (test, cards, nax, source, want) in arrays {
        checks.case(test, |c| {
            let dim = slice_dim(nax, source, &full);
            let fs = slice(&read_cards(cards)?, nax, source, &pixel)?;
            c.check_write(&fs, &dim, false, TOL, PIXTOL)?;
            c.check_cards(&fs, &dim, false, want)
        });
    }
    checks.finish();
}

/// Arrays in which the change along a world axis from one pixel to the next is
/// not much larger than the rounding errors in its values. None of these should
/// need a look-up table, even if one is allowed.
#[test]
fn small() {
    // The radio velocity, which is found from a frequency that changes by a few
    // times its rounding error over the whole image.
    let velocity = [
        "CTYPE1  = 'FREQ    '",
        "CTYPE2  = 'RA---TAN'",
        "CTYPE3  = 'DEC--TAN'",
        "CUNIT1  = 'Hz      '",
        "RESTFRQ = 1.420405752E+09",
        "CRPIX1  = 1.0",
        "CRPIX2  = 20.5",
        "CRPIX3  = 15.5",
        "CRVAL1  = 1.42E+09",
        "CRVAL2  = 150.125",
        "CRVAL3  = 32.25",
        "CDELT1  = 1.0E+04",
        "CDELT2  = -5.0E-5",
        "CDELT3  = 5.0E-5",
        "PC1_1   = 2.0E-12",
        "PC1_3   = 1.0",
        "PC2_1   = 1.0",
        "PC2_2   = 0.0",
        "PC3_2   = 1.0",
        "PC3_3   = 0.0",
    ];

    // The right ascension changes by a billionth of a pixel per channel.
    // Positions within about 1.0E-11 degrees of the reference point are not
    // distinguished from it when finding a pixel position.
    let drift = [
        "CTYPE1  = 'RA---TAN'",
        "CTYPE2  = 'DEC--TAN'",
        "CTYPE3  = 'WAVE    '",
        "CUNIT3  = 'nm      '",
        "CRPIX1  = 250.0",
        "CRPIX2  = 1.0",
        "CRPIX3  = 1.0",
        "CRVAL1  = 150.125",
        "CRVAL2  = 32.25",
        "CRVAL3  = 656.3",
        "CDELT1  = -2.0E-4",
        "CDELT2  = 2.0E-4",
        "CDELT3  = 0.1",
        "PC1_1   = 1.0E-9",
        "PC1_2   = 1.0",
        "PC2_2   = 0.0",
        "PC2_3   = 1.0",
        "PC3_1   = 1.0",
        "PC3_3   = 0.0",
    ];

    // An interferometer image with pixels of a few micro-arcseconds. It is
    // rotated by a small angle, so the change in right ascension along the
    // second pixel axis is small, but is larger than its rounding error.
    let vlbi = [
        "CTYPE1  = 'RA---SIN'",
        "CTYPE2  = 'DEC--SIN'",
        "CTYPE3  = 'FREQ    '",
        "CUNIT3  = 'Hz      '",
        "CRPIX1  = 20.5",
        "CRPIX2  = 15.5",
        "CRPIX3  = 1.0",
        "CRVAL1  = 150.125",
        "CRVAL2  = 32.25",
        "CRVAL3  = 2.3E+11",
        "CDELT1  = -1.0E-9",
        "CDELT2  = 1.0E-9",
        "CDELT3  = 1.0E+09",
        "PC1_2   = -1.0E-4",
        "PC2_1   = 1.0E-4",
    ];

    // A wavelength that is linear in frequency and varies along both pixel
    // axes, as do the dates. The rounding error in a date is equivalent to about
    // a thousandth of a pixel.
    let coupled = [
        "CTYPE1  = 'WAVE-F2W'",
        "CTYPE2  = 'MJD     '",
        "CUNIT1  = 'nm      '",
        "CUNIT2  = 'd       '",
        "CRPIX1  = 32.0",
        "CRPIX2  = 1.0",
        "CRVAL1  = 500.0",
        "CRVAL2  = 60000.0",
        "CDELT1  = 0.5",
        "CDELT2  = 1.0E-8",
        "PC1_2   = 0.1",
        "PC2_1   = 0.5",
    ];

    let image = [1, 2, 0];
    let dim = [40, 30];
    let (nchan, ntime) = (64, 100);
    let pixel = [1.0, 1.0, 1.0];

    let mut checks = Checks::default();
    checks.case("small-velocity", |c| {
        let mut fs = slice(&read_cards(&velocity)?, 2, &image, &pixel)?;
        fs.with_integrity(|frame| {
            spec_frame(frame).set_system(SpecSystem::Vradio)?;
            frame.set_unit(1, "m/s")
        })?;
        c.check_write(&fs, &dim, false, TOL, PIXTOL)?;
        c.check_cards(&fs, &dim, true, &["CTYPE3  = 'VRAD    '"])
    });
    checks.case("small-drift", |c| {
        let fs = slice(&read_cards(&drift)?, 1, &[1, 0, 0], &pixel)?;
        c.check_write(&fs, &[500], false, TOL, 0.05)
    });
    checks.case("small-vlbi", |c| {
        let fs = slice(&read_cards(&vlbi)?, 2, &image, &pixel)?;
        c.check_write(&fs, &dim, false, TOL, 10.0 * PIXTOL)
    });

    // Dates with a spacing of 2.2 microseconds. This is less than four times
    // larger than the interval between numbers that can be told apart.
    checks.case("small-time", |c| {
        let dates = MathMap::new(
            1,
            1,
            &["t=60000+2.55E-11*(y-1)"],
            &["y=1+(t-60000)/2.55E-11"],
        )?;
        let fs = frameset(Box::new(dates), simple_axis("MJD", "d")?)?;
        c.check_write(&fs, &[ntime], false, TOL, 0.5)?;
        c.check_cards(&fs, &[ntime], true, &["CTYPE1  = 'MJD     '"])
    });

    // The same in a spectrogram, with a delay between one channel and the next.
    checks.case("small-spectrogram", |c| {
        let delayed = MathMap::new(
            2,
            2,
            &["f=1.42E9+1E5*(x-1)", "t=60000+2.55E-11*(y-1+0.5*(x-1))"],
            &["x=1+(f-1.42E9)/1E5", "y=1+(t-60000)/2.55E-11-0.5*(x-1)"],
        )?;
        let mut freq = SpecFrame::new(SpecSystem::Freq);
        freq.set_unit(1, "Hz")?;
        let frame = CmpFrame::new(Box::new(freq), simple_axis("MJD", "d")?)?;
        let fs = frameset(Box::new(delayed), Box::new(frame))?;
        c.check_write(&fs, &[nchan, ntime], false, TOL, 0.5)
    });

    checks.case("small-coupled", |c| {
        let fs = read_cards(&coupled)?;
        let want = ["CTYPE1  = 'WAVE-F2W'", "CTYPE2  = 'MJD     '"];
        c.check_write(&fs, &[nchan, ntime], false, 1.0e-4, 0.05)?;
        c.check_cards(&fs, &[nchan, ntime], false, &want)
    });
    checks.finish();
}

/// The forms of array in which [`spectra`] checks a spectral axis.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// The spectral axis on its own.
    Spectrum,
    /// The spectral axis and two celestial axes.
    Cube,
    /// An image across which the spectral value varies.
    Image,
}

/// Spectral axes that describe one quantity and are linear in another. Each one
/// is checked on its own, in a cube, and in an image across which the spectral
/// value varies.
#[test]
fn spectra() {
    use SpecSystem::{
        Airwave, Beta, Energy, Freq, Redshift, Voptical, Vradio, Vrel, Wavelen, Wavenum,
    };
    let specs = [
        (Freq, "Hz"),
        (Energy, "J"),
        (Wavenum, "1/m"),
        (Wavelen, "m"),
        (Airwave, "m"),
        (Vradio, "m/s"),
        (Voptical, "km/s"),
        (Redshift, " "),
        (Beta, " "),
        (Vrel, "km/s"),
    ];

    // The quantity in which the axis is linear, or `None` for the logarithm of
    // the quantity described.
    let linear = [Some(Freq), Some(Wavelen), Some(Airwave), Some(Vrel), None];
    let freqs = [1.42e9, 5.0e14, 1.5e18];
    let shapes = [
        (Shape::Spectrum, "spectrum"),
        (Shape::Cube, "cube"),
        (Shape::Image, "image"),
    ];
    let mut checks = Checks::default();
    for (system, unit) in specs {
        for lin in linear {
            for f0 in freqs {
                // Conversions between wavelength in air and in vacuum are only
                // defined for visible light. A logarithmic axis cannot have
                // negative values.
                let air = system == Airwave || lin == Some(Airwave);
                if (air && f0 != 5.0e14) || (lin.is_none() && system.is_velocity()) {
                    continue;
                }
                for (shape, name) in shapes {
                    let test = format!(
                        "{name}-{}-{}-{}Hz",
                        system.as_str(),
                        lin.map_or("LOG", |s| s.as_str()),
                        sig1(f0)
                    );
                    checks.case(&test, |c| {
                        let fs = spectral_array(shape, system, unit, lin, f0)?;
                        let dim: &[i32] = match shape {
                            Shape::Spectrum => &[100],
                            _ => &[40, 30, 100],
                        };
                        c.check_write(&fs, dim, false, TOL, PIXTOL)
                    });
                }
            }
        }
    }
    unusual_spectra(&mut checks);
    checks.finish();
}

/// An array with a spectral axis of 100 pixels that describes `system` and is
/// linear in `linear`, or in the logarithm of `system` if that is `None`. The
/// frequencies are a little larger than `f0`.
fn spectral_array(
    shape: Shape,
    system: SpecSystem,
    unit: &str,
    linear: Option<SpecSystem>,
    f0: f64,
) -> Outcome<FrameSet> {
    // Create a spectral Frame that describes the linear quantity, and find its
    // values at the two ends of the spectrum. The source is at the reference
    // position of the celestial axes, if there are any.
    let mut frame = frequency(StdOfRest::Barycentric)?;
    frame.set_rest_freq(f0);
    if shape != Shape::Spectrum {
        let fk5 = SkyFrame::new(SkySystem::Fk5);
        frame.set_ref_ra(fk5.unformat(1, "10:00:30")?.0);
        frame.set_ref_dec(fk5.unformat(2, "32:15:00")?.0);
    }
    let mut linframe = frame.clone();
    linframe.set_system(linear.unwrap_or(system))?;
    linframe.clear_unit(1)?;
    let ends = frame
        .convert_to(&mut linframe, &[])?
        .ok_or("the spectral systems cannot be converted")?
        .tran1(&[1.001 * f0, 1.06 * f0], true)?;
    let ends = [ends[0], ends[1]];

    // Create the spectrum, then change it to describe the required quantity.
    let map = if linear.is_none() {
        let exp = MathMap::new(1, 1, &["s=exp(x)"], &["x=log(s)"])?;
        Box::new(window([1.0, 100.0], ends.map(f64::ln))?.then(Box::new(exp))?)
    } else {
        window([1.0, 100.0], ends)?
    };
    let mut fs = frameset(map, Box::new(linframe))?;
    set_spec_system(&mut fs, system)?;
    fs.set_unit(1, unit)?;
    if shape == Shape::Spectrum {
        return Ok(fs);
    }

    // Use it as the spectral axis of a cube.
    let whole = cube(3, false, "WAVE", "m", 1.0, 1.0)?;
    let (sky, _) = pick_axes(whole.current(), &[1, 2])?;
    let (_, skymap) = mapping(&whole)?
        .map_split(&[1, 2])?
        .ok_or("the celestial axes cannot be separated")?;
    let mut map: DynMapping = Box::new(skymap.alongside(mapping(&fs)?)?);
    if shape == Shape::Image {
        #[rustfmt::skip]
        let tilt = vec![
            1.0, 0.0, 0.0,
            0.0, 1.0, 0.0,
            0.75, 0.25, 1.0,
        ];
        let tilt: DynMapping = Box::new(MatrixMap::new(Array2::from_shape_vec((3, 3), tilt)?)?);
        map = Box::new(tilt.then(map)?);
    }
    let frame = CmpFrame::new(sky, fs.current().snapshot())?;
    let fs = frameset(map, Box::new(frame))?;

    // Take a slice that is not perpendicular to the spectral axis.
    match shape {
        Shape::Image => slice(&fs, 2, &[1, 2, 0], &[1.0, 1.0, 10.0]),
        _ => Ok(fs),
    }
}

/// The cases of [`spectra`] that test one kind of spectral axis each.
fn unusual_spectra(checks: &mut Checks) {
    let nchan = [100];
    let dim = [40, 30, 100];
    let source = [1, 2, 0];
    let pixel = [1.0, 1.0, 10.0];

    // A wavelength scale that departs from a straight line by a twentieth of a
    // pixel is close enough to be written as linear. The header should still
    // give the rest frame.
    checks.case("almost-linear", |c| {
        let mut topo = SpecFrame::new(SpecSystem::Wavelen);
        topo.set_unit(1, "nm")?;
        topo.set_std_of_rest(StdOfRest::Topocentric)?;
        let fs = frameset(quadratic(500.0, 0.5, 1.0e-5)?, Box::new(topo))?;
        c.check_write(&fs, &nchan, false, 1.0e-3, 0.1)
    });

    // The echo of a planetary radar. The range of frequencies is so small that
    // the rounding errors in them are significant compared with the largest
    // departure from a straight line that is usually allowed. The header should
    // still use the original units.
    checks.case("narrow-spectrum", |c| {
        let map = window([1.0, 100.0], [2.38e9, 2.38e9 + 0.99])?;
        let fs = frameset(map, Box::new(frequency(StdOfRest::Topocentric)?))?;
        let want = [
            "CTYPE1  = 'FREQ    '",
            "CUNIT1  = 'Hz      '",
            "SPECSYS = 'TOPOCENT'",
        ];
        c.check_write(&fs, &nchan, false, TOL, 1.0e-3)?;
        c.check_cards(&fs, &nchan, false, &want)
    });

    // Images in which the value on the third world axis changes by about 1.0E-9
    // (frequency) or 1.0E-10 (distance) of itself. A departure from a straight
    // line of a few rounding errors is then about 1.0E-7 of the change in value.
    // The axis should always be described as linear, and not by some algorithm
    // that happens to fit as well.
    for i in 0..60 {
        for (ctype, cunit, value, power) in
            [("FREQ", "Hz", 1.42e9, -8.94), ("DIST", "m", 244.6, -10.2)]
        {
            checks.case(&format!("tiny-change-{ctype}-{i}"), |c| {
                let change = 10.0_f64.powf(power + 0.007 * f64::from(i));
                let fs = cube(3, true, ctype, cunit, value, value * change / 27.5)?;
                let fs = slice(&fs, 2, &source, &pixel)?;
                c.check_cards(&fs, &dim, false, &[&format!("CTYPE3  = '{ctype}    '")])
            });
        }
    }

    // Radio spectra in which the frequency decreases from 1.4 GHz in steps of 10
    // MHz. There are 100 channels, but if this is not known when the header is
    // written then a larger number is assumed, and the frequency is not positive
    // in some of those. The wavelength is infinite in one of them, and a velocity
    // does not depend on the sign of the frequency.
    for system in [
        SpecSystem::Wavelen,
        SpecSystem::Vrel,
        SpecSystem::Voptical,
        SpecSystem::Beta,
    ] {
        checks.case(&format!("wide-spectrum-{}", system.as_str()), |c| {
            let mut frame = frequency(StdOfRest::Topocentric)?;
            frame.set_rest_freq(1.42e9);
            let map = window([1.0, 100.0], [1.4e9, 1.4e9 - 99.0e7])?;
            let mut fs = frameset(map, Box::new(frame))?;
            set_spec_system(&mut fs, system)?;
            c.check_write(&fs, &[-100], false, TOL, PIXTOL)
        });
    }

    // The same for cubes of unknown size, and slices through them, in which the
    // spectral value changes along every pixel axis.
    let unknown = [-40, -30, -20];
    for (ctype, cunit, crval, cdelt) in [
        ("WAVE-F2W", "m", 6.563e-7, 5.0e-9),
        ("FREQ-W2F", "Hz", 4.57e14, 4.0e12),
    ] {
        checks.case(&format!("wide-cube-{ctype}"), |c| {
            let fs = cube(3, true, ctype, cunit, crval, cdelt)?;
            c.check_write(&fs, &unknown, false, TOL, PIXTOL)
        });
        checks.case(&format!("wide-image-{ctype}"), |c| {
            let fs = cube(3, true, ctype, cunit, crval, cdelt)?;
            let fs = slice(&fs, 2, &source, &pixel)?;
            c.check_write(&fs, &unknown, false, TOL, PIXTOL)
        });
    }

    // The velocities in this cube differ by less than a millimeter per second,
    // so the effect of rounding errors is not negligible. The header should not
    // say that the velocity, which is linear in frequency, is related to
    // frequency by a non-linear algorithm.
    checks.case("tiny-velocity", |c| {
        let fs = cube(3, true, "VRAD", "m/s", 1.5e6, 2.0e-6)?;
        c.check_cards(&fs, &[40, 30, 20], false, &["CTYPE3  = 'VRAD    '"])
    });

    // The header of a cube with a single channel should still say that the
    // wavelength is linear in frequency.
    checks.case("one-channel", |c| {
        let onechan = [40, 30, 1];
        let fs = cube(3, false, "WAVE-F2W", "m", 6.563e-7, 2.5e-10)?;
        c.check_write(&fs, &onechan, false, TOL, PIXTOL)?;
        c.check_cards(&fs, &onechan, false, &["CTYPE3  = 'WAVE-F2W'"])
    });
}

/// Arrays in which a spectral axis, a simple axis or a pair of celestial axes
/// can only be described by a look-up table. Use every order of the pixel axes
/// and of the world axes. Each world axis varies along a different pixel axis,
/// or is constant, or the two celestial axes both vary along the same pixel axis
/// (as they do along a slit).
#[test]
fn tables() {
    // The name of each kind of array, whether the celestial axes need a table,
    // and the other axis if that needs one.
    let kinds = [
        ("spectrum-table", false, "FREQ"),
        ("simple-table", false, "DIST"),
        ("sky-table", true, ""),
        ("all-table", true, "WAVE"),
    ];
    let orders = [
        [1, 2, 3],
        [1, 3, 2],
        [2, 1, 3],
        [2, 3, 1],
        [3, 1, 2],
        [3, 2, 1],
    ];
    let slices = [
        [1, 2, 0],
        [2, 1, 0],
        [1, 0, 2],
        [2, 0, 1],
        [0, 1, 2],
        [0, 2, 1],
        [1, 1, 2],
        [2, 2, 1],
    ];
    let sources: Vec<(usize, [usize; 3])> = orders
        .map(|s| (3, s))
        .into_iter()
        .chain(slices.map(|s| (2, s)))
        .collect();
    let full = [60, 60, 100];
    let pixel = [15.0, 15.0, 15.0];
    let digits = |axes: [usize; 3]| axes.map(|a| a.to_string()).concat();

    let mut checks = Checks::default();
    for (name, sky, other) in kinds {
        for &(nax, source) in &sources {
            // A pair of celestial axes cannot be described by a look-up table if
            // one of them is constant.
            if sky && (source[0] == 0 || source[1] == 0) {
                continue;
            }
            for order in orders {
                let test = format!("{name}-{}-{}", digits(source), digits(order));
                checks.case(&test, |c| {
                    let fs = tabulated_cube(sky, other)?;
                    let mut fs = slice(&fs, nax, &source, &pixel)?;
                    let dim = slice_dim(nax, &source, &full);
                    fs.perm_axes(&order)?;
                    c.check_write(&fs, &dim, true, TABTOL, TABPIXTOL)
                });
            }
        }
    }

    // A spectrum with no celestial axes.
    checks.case("spectrum-only-table", |c| {
        let mut frame = SpecFrame::new(SpecSystem::Freq);
        frame.set_unit(1, "Hz")?;
        let fs = frameset(quadratic(1.0e6, 1.0e3, 10.0)?, Box::new(frame))?;
        c.check_write(&fs, &full[2..], true, TABTOL, TABPIXTOL)
    });
    checks.finish();
}

/// A cube with two celestial axes, which need a look-up table if `tabulate_sky`
/// is true, and another axis. If `other` is not empty, it names the quantity on
/// the other axis, which then needs a look-up table.
fn tabulated_cube(tabulate_sky: bool, other: &str) -> Outcome<FrameSet> {
    // Separate the celestial and spectral axes of a cube.
    let whole = cube(3, false, "FREQ", "Hz", 3.45e11, 1.0e7)?;
    let map = mapping(&whole)?;
    let split = |axes: &[usize]| -> Outcome<(DynFrame, DynMapping)> {
        let (frame, _) = pick_axes(whole.current(), axes)?;
        let (_, part) = map
            .map_split(axes)?
            .ok_or("the axes of the cube cannot be separated")?;
        Ok((frame, part))
    };
    let (mut sky, mut skymap) = split(&[1, 2])?;
    let (mut spectrum, mut othermap) = split(&[3])?;

    // Replace the celestial axes if they need a look-up table. The source is
    // then taken to be at the position of the first pixel when the header is
    // read.
    if tabulate_sky {
        let icrs = SkyFrame::new(SkySystem::Icrs);
        skymap =
            Box::new(quadratic(2.6, 1.0e-4, 1.0e-6)?.alongside(quadratic(0.5, 1.0e-4, 1.0e-6)?)?);
        spec_frame(spectrum.as_mut()).set_ref_pos(Some(&icrs), 2.600101, 0.500101)?;
        sky = Box::new(icrs);
    }

    // Replace the other axis if it needs a look-up table. The name of a simple
    // axis cannot have more than four characters, since "-TAB" is added to it in
    // the header. The frequencies are so far below the default rest frequency
    // that the corresponding velocities are all equal to the speed of light.
    match other {
        "DIST" => {
            spectrum = simple_axis("DIST", "mm")?;
            othermap = quadratic(500.0, 0.5, 0.005)?;
        }
        "WAVE" => {
            spec_frame(spectrum.as_mut()).set_system(SpecSystem::Wavelen)?;
            spectrum.set_unit(1, "nm")?;
            othermap = quadratic(500.0, 0.5, 0.005)?;
        }
        "FREQ" => {
            spec_frame(spectrum.as_mut()).clear_rest_freq();
            othermap = quadratic(1.0e6, 1.0e3, 10.0)?;
        }
        _ => {}
    }

    // Put them together.
    frameset(
        Box::new(skymap.alongside(othermap)?),
        Box::new(CmpFrame::new(sky, spectrum)?),
    )
}

/// An array with one pixel axis and two world axes, of which the first is
/// logarithmic. The inverse transformation finds the pixel position from both
/// world coordinates. If the second is held fixed, the position is a linear
/// function of the first, even though the first is not a linear function of
/// position.
#[test]
fn log() {
    let mut checks = Checks::default();
    checks.case("log-axis", |c| {
        let map = MathMap::new(
            1,
            2,
            &["d=exp(0.01*x)", "p=0.5*x"],
            &["x=2*p*d/exp(0.02*p)"],
        )?;
        let frame = BasicFrameBuilder::new(2)
            .domain("DIST-POS")
            .symbol(1, "DIST")
            .symbol(2, "POS")
            .build()?;
        let fs = frameset(Box::new(map), Box::new(frame))?;
        let want = ["CTYPE1  = 'DIST-LOG'", "CTYPE2  = 'POS     '"];
        c.check_write(&fs, &[100], false, TOL, PIXTOL)?;
        c.check_cards(&fs, &[100], false, &want)
    });
    checks.finish();
}

/// An array with 1000 pixels on each of two axes, in which the first world
/// coordinate is `x + k*( x - 500 )*( y - 500 )` and any others are linear.
fn cross_term(k: f64, nout: usize) -> Outcome<FrameSet> {
    let u = format!("u=x+{k:E}*(x-500)*(y-500)");
    let x = format!("x=(u+500*{k:E}*(v-500))/(1+{k:E}*(v-500))");
    let map = MathMap::new(
        2,
        nout,
        &[&u[..], "v=y", "w=x+2*y"][..nout],
        &[&x[..], "y=v"],
    )?;
    let mut frame = simple_axis("AX1", "")?;
    for i in 2..=nout {
        frame = Box::new(CmpFrame::new(frame, simple_axis(&format!("AX{i}"), "")?)?);
    }
    frameset(Box::new(map), frame)
}

/// Mappings that are linear along every line that is parallel to a pixel axis,
/// but are not linear as a whole.
#[test]
fn cross() {
    let dim = [1000, 1000];
    let mut checks = Checks::default();

    // The effect of one axis depends on the position on another. This changes
    // the first world coordinate by up to 25 pixels.
    checks.case("cross-term", |c| {
        c.check_refused(&cross_term(1.0e-4, 2)?, &dim)
    });
    checks.case("cross-term-3axes", |c| {
        c.check_refused(&cross_term(1.0e-4, 3)?, &dim)
    });

    // It does not matter if the array has a single pixel on the other axis. This
    // is so for an axis with an index larger than the value of NAXIS.
    checks.case("cross-term-one-row", |c| {
        c.check_write(&cross_term(1.0e-4, 2)?, &[1000, 1], false, TOL, PIXTOL)
    });
    checks.case("cross-term-beyond-naxis", |c| {
        c.check_write(&cross_term(1.0e-4, 2)?, &[1000, 0], false, TOL, PIXTOL)
    });

    // If the change is no more than 0.025 of a pixel, it can be ignored.
    checks.case("small-cross-term", |c| {
        c.check_write(&cross_term(1.0e-7, 2)?, &dim, false, 1.0e-4, 0.1)
    });
    checks.case("small-cross-term-3axes", |c| {
        c.check_write(&cross_term(1.0e-7, 3)?, &dim, false, 1.0e-4, 0.1)
    });

    // An image slicer. Every 100 rows of the image show a different slit, and
    // the slits are side by side, so the position along a slit increases with
    // row number within each group of rows but then starts again.
    checks.case("slicer", |c| {
        let matrix = Array2::from_shape_vec((3, 2), vec![1.0, 0.0, 0.0, 1.0, 0.0, 0.0])?;
        let mut slits: Vec<DynMapping> = Vec::new();
        for i in 0..10 {
            let first: DynMapping = Box::new(ShiftMap::new(vec![0.0, -100.0 * f64::from(i)])?);
            let position = ShiftMap::new(vec![0.0, 0.0, 7.0 * f64::from(i)])?;
            let slit: DynMapping = Box::new(first.then(Box::new(MatrixMap::new(matrix.clone())?))?);
            slits.push(Box::new(slit.then(Box::new(position))?));
        }
        let selector = MathMap::new(2, 1, &["slit=int((y-1)/100)+1"], &["x", "y"])?;
        let map = SwitchMap::new(Some(Box::new(selector)), None, slits)?;
        let frame = BasicFrameBuilder::new(3).build()?;
        c.check_refused(&frameset(Box::new(map), Box::new(frame))?, &dim)
    });
    checks.finish();
}

/// Maps of the whole sky, in each projection that can show it. The coordinate
/// system is changed after the header has been read, so the header must describe
/// the map with a new reference point and a new position for the pole. A map in
/// most of these projections has the same celestial coordinates along its left
/// and right edges, and the two can be confused because of rounding errors. That
/// must not make the map appear to be distorted.
#[test]
fn wholesky() {
    let maps = [
        ("CYP", [50.5, 25.5], [100, 50]),
        ("CEA", [50.5, 25.5], [100, 50]),
        ("CAR", [50.5, 25.5], [100, 50]),
        ("MER", [50.5, 25.5], [100, 50]),
        ("SFL", [50.5, 25.5], [100, 50]),
        ("PAR", [50.5, 25.5], [100, 50]),
        ("MOL", [50.5, 25.5], [100, 50]),
        ("AIT", [50.5, 25.5], [100, 50]),
        ("HPX", [50.5, 25.5], [100, 50]),
        ("ARC", [50.5, 50.5], [100, 100]),
        ("ZEA", [32.5, 32.5], [64, 64]),
        ("XPH", [50.5, 50.5], [100, 100]),
        ("TSC", [88.0, 38.0], [100, 75]),
        ("QSC", [88.0, 38.0], [100, 75]),
    ];
    let mut checks = Checks::default();
    for (name, crpix, dim) in maps {
        for dec in [0.0, 60.0] {
            checks.case(&format!("wholesky-{name}-dec{dec}"), |c| {
                let mut fs = read_cards(&[
                    format!("CTYPE1  = 'RA---{name}'"),
                    format!("CTYPE2  = 'DEC--{name}'"),
                    "RADESYS = 'ICRS'".into(),
                    format!("CRPIX1  = {:.1}", crpix[0]),
                    format!("CRPIX2  = {:.1}", crpix[1]),
                    "CRVAL1  = 120.0".into(),
                    format!("CRVAL2  = {dec:.1}"),
                    "CDELT1  = -3.6".into(),
                    "CDELT2  = 3.6".into(),
                ])?;
                set_sky_system(&mut fs, SkySystem::Ecliptic)?;
                c.check_write(&fs, &dim, false, TOL, PIXTOL)
            });
        }
    }
    checks.finish();
}

/// Maps of the whole sky in the HPX projection. Near the poles the sky is cut
/// into facets, whose edges are at 45 degrees to the pixel axes and pass through
/// many pixel centers. A position on an edge has the same celestial coordinates
/// as one on the edge of the next facet, and the two can be confused because of
/// rounding errors. That must not make the map appear to be distorted.
#[test]
fn facets() {
    let mut checks = Checks::default();
    for sized in [false, true] {
        let dim = if sized { [720, 360] } else { [-720, -360] };
        for reversed in [false, true] {
            for nfacet in [4, 3] {
                for lon in [0.0, 180.0] {
                    let name = format!(
                        "facets-{nfacet}-ra{lon}{}{}",
                        if reversed { "-reversed" } else { "" },
                        if sized { "" } else { "-nosize" }
                    );
                    checks.case(&name, |c| {
                        let mut fs = read_cards(&[
                            "CTYPE1  = 'RA---HPX'".into(),
                            "CTYPE2  = 'DEC--HPX'".into(),
                            "RADESYS = 'ICRS'".into(),
                            format!("PV2_1   = {nfacet}"),
                            "PV2_2   = 3".into(),
                            "CRPIX1  = 360.5".into(),
                            "CRPIX2  = 180.5".into(),
                            format!("CRVAL1  = {lon:.1}"),
                            "CRVAL2  = 0.0".into(),
                            "CDELT1  = -0.5".into(),
                            "CDELT2  = 0.5".into(),
                        ])?;
                        if reversed {
                            let flip = MatrixMap::diagonal(2, 2, &[-1.0, 1.0])?;
                            let frame = fs.frame(FrameRef::Current)?.snapshot();
                            fs = frameset(Box::new(mapping(&fs)?.then(Box::new(flip))?), frame)?;
                        }
                        c.check_write(&fs, &dim, false, TOL, PIXTOL)
                    });
                }
            }
        }
    }
    checks.finish();
}

/// The LONPOLE keyword in the header of an image.
#[derive(Clone, Copy, PartialEq)]
enum Lonpole {
    /// The header does not have it.
    Absent,
    /// It has its default value.
    Default,
    /// It has another value.
    Other,
}

/// Images in every projection, with and without the LONPOLE keyword. They have
/// the reference point at a pole or elsewhere, and cover 20 degrees or the whole
/// sky. LONPOLE and LATPOLE must be written only if they are needed.
#[test]
fn projections() {
    // The projections and their parameters, with the native latitude of the
    // reference point.
    let projections = [
        ("AZP", 90.0, [2.0, 0.0, 0.0]),
        ("TAN", 90.0, [0.0, 0.0, 0.0]),
        ("STG", 90.0, [0.0, 0.0, 0.0]),
        ("SIN", 90.0, [0.0, 0.0, 0.0]),
        ("ARC", 90.0, [0.0, 0.0, 0.0]),
        ("ZPN", 90.0, [1.0, 0.0, 0.1]),
        ("ZEA", 90.0, [0.0, 0.0, 0.0]),
        ("AIR", 90.0, [45.0, 0.0, 0.0]),
        ("AZP", 90.0, [2.0, 30.0, 0.0]),
        ("SZP", 90.0, [2.0, 30.0, 60.0]),
        ("SIN", 90.0, [0.1, 0.2, 0.0]),
        ("XPH", 90.0, [0.0, 0.0, 0.0]),
        ("SZP", 90.0, [2.0, 90.0, 60.0]),
        ("SZP", 90.0, [2.0, 30.0, 90.0]),
        ("CYP", 0.0, [1.0, 0.7, 0.0]),
        ("CEA", 0.0, [0.5, 0.0, 0.0]),
        ("CAR", 0.0, [0.0, 0.0, 0.0]),
        ("MER", 0.0, [0.0, 0.0, 0.0]),
        ("SFL", 0.0, [0.0, 0.0, 0.0]),
        ("PAR", 0.0, [0.0, 0.0, 0.0]),
        ("MOL", 0.0, [0.0, 0.0, 0.0]),
        ("AIT", 0.0, [0.0, 0.0, 0.0]),
        ("COP", 45.0, [45.0, 25.0, 0.0]),
        ("COE", 45.0, [45.0, 25.0, 0.0]),
        ("COD", 45.0, [45.0, 25.0, 0.0]),
        ("COO", 45.0, [45.0, 25.0, 0.0]),
        ("BON", 0.0, [45.0, 0.0, 0.0]),
        ("PCO", 0.0, [0.0, 0.0, 0.0]),
        ("TSC", 0.0, [0.0, 0.0, 0.0]),
        ("CSC", 0.0, [0.0, 0.0, 0.0]),
        ("QSC", 0.0, [0.0, 0.0, 0.0]),
        ("HPX", 0.0, [4.0, 3.0, 0.0]),
    ];

    // The size of a pixel in degrees, the LONPOLE keyword, and whether the
    // coordinate system is changed after the header has been read, which changes
    // the value of LONPOLE.
    let forms = [
        ("small", 0.2, Lonpole::Absent, false),
        ("wide", 3.6, Lonpole::Absent, false),
        ("wide-default", 3.6, Lonpole::Default, false),
        ("small-lonpole", 0.2, Lonpole::Other, false),
        ("wide-lonpole", 3.6, Lonpole::Other, false),
        ("small-ecliptic", 0.2, Lonpole::Absent, true),
    ];
    let dim = [100, 100];

    let mut checks = Checks::default();
    for (iproj, (name, theta0, pv)) in projections.into_iter().enumerate() {
        for dec in [-90.0_f64, -30.0, 60.0, 90.0] {
            for (form, pixel, lonpole, ecliptic) in forms {
                // If the reference point is at a celestial pole, but not at a
                // native one, the default is the only possible value of LONPOLE.
                if lonpole == Lonpole::Other && dec.abs() == 90.0 && theta0 != 90.0 {
                    continue;
                }

                // The faces of a cube cover native longitudes from -45 to 315
                // degrees.
                let cubic = name.ends_with("SC");
                let crpix1 = if cubic && pixel > 1.0 { 88.0 } else { 40.5 };
                let mut cards = vec![
                    format!("CTYPE1  = 'RA---{name}'"),
                    format!("CTYPE2  = 'DEC--{name}'"),
                    "RADESYS = 'ICRS'".into(),
                    "CRVAL1  = 120.0".into(),
                    format!("CRVAL2  = {dec:.1}"),
                    format!("CRPIX1  = {crpix1:.1}"),
                    "CRPIX2  = 45.5".into(),
                    format!("CDELT1  = {:.1}", -pixel),
                    format!("CDELT2  = {pixel:.1}"),
                ];
                for (m, value) in pv.iter().enumerate().filter(|(_, v)| **v != 0.0) {
                    cards.push(format!("PV2_{}   = {value:.1}", m + 1));
                }
                let default = if dec >= theta0 { 0.0 } else { 180.0 };
                match lonpole {
                    Lonpole::Absent => {}
                    Lonpole::Default => cards.push(format!("LONPOLE = {default:.1}")),
                    Lonpole::Other => cards.push(format!("LONPOLE = {:.1}", default + 30.0)),
                }

                checks.case(&format!("proj{}-{name}-dec{dec}-{form}", iproj + 1), |c| {
                    let mut fs = read_cards(&cards)?;
                    if ecliptic {
                        set_sky_system(&mut fs, SkySystem::Ecliptic)?;
                    }
                    let (tol, pixtol) = match name {
                        "CSC" => (CSCTOL, CSCPIXTOL),
                        _ => (TOL, PIXTOL),
                    };
                    c.check_write(&fs, &dim, false, tol, pixtol)?;

                    // The original header did not need LONPOLE and LATPOLE in the
                    // first two forms, so the new one does not need them either.
                    if lonpole == Lonpole::Absent
                        && !ecliptic
                        && let Some(mut fc) = write_header(&fs, &dim, false)?
                        && (fc.test_fits(Some("LONPOLE"))? == Some(true)
                            || fc.test_fits(Some("LATPOLE"))? == Some(true))
                    {
                        c.fail("the header has a LONPOLE or LATPOLE keyword");
                    }
                    Ok(())
                });
            }
        }
    }
    checks.finish();
}

/// Images with the reference point at a pole of the native coordinates, and at
/// or very close to a celestial pole. The projections are not symmetrical about
/// the reference point, so the orientation can only be described by LONPOLE. The
/// native longitude of the celestial pole is the value of LONPOLE, but it cannot
/// be found accurately by transforming the celestial pole.
#[test]
fn nearpole() {
    let projections: [(&str, &[&str]); 5] = [
        ("AZP", &["PV2_1   = 2.0", "PV2_2   = 30.0"]),
        (
            "SZP",
            &["PV2_1   = 2.0", "PV2_2   = 30.0", "PV2_3   = 60.0"],
        ),
        ("SIN", &["PV2_1   = 0.1", "PV2_2   = 0.2"]),
        ("XPH", &[]),
        ("CAR", &["PV1_0   = 1.0", "PV1_1   = 0.0", "PV1_2   = 90.0"]),
    ];
    let mut checks = Checks::default();
    for (name, pv) in projections {
        for distance in [0.0, 1.0e-13, 1.0e-12, 1.0e-10, 1.0e-8, 1.0e-6] {
            for (pole, sign) in [("north", 1.0), ("south", -1.0)] {
                for (form, lonpole) in [("default", None), ("lonpole", Some("LONPOLE = 50.0"))] {
                    let test = format!("nearpole-{name}-{pole}{}-{form}", sig1(distance));
                    checks.case(&test, |c| {
                        let mut cards = vec![
                            format!("CTYPE1  = 'RA---{name}'"),
                            format!("CTYPE2  = 'DEC--{name}'"),
                            "RADESYS = 'ICRS'".into(),
                            "CRPIX1  = 40.5".into(),
                            "CRPIX2  = 45.5".into(),
                            "CRVAL1  = 120.0".into(),
                            format!("CRVAL2  = {}", sig17(sign * (90.0 - distance))),
                            "CDELT1  = -0.2".into(),
                            "CDELT2  = 0.2".into(),
                        ];
                        cards.extend(pv.iter().copied().chain(lonpole).map(String::from));
                        c.check_write(&read_cards(&cards)?, &[100, 100], false, TOL, PIXTOL)
                    });
                }
            }
        }
    }
    checks.finish();
}

/// Images in which projection parameters for the longitude axis shift the
/// fiducial point (the position given by the CRVAL values), before and after the
/// coordinate system is changed. The orientation of a zenithal projection can
/// usually be described by rotating the image about its reference pixel, but not
/// if the fiducial point has been shifted. (Galactic coordinates are not used as
/// their conversion matrix is only given to 12 decimal places, so it is not an
/// exact rotation and no header can describe it to the accuracy tested here.)
#[test]
fn fiducial() {
    let mut checks = Checks::default();
    for name in [
        "TAN", "SIN", "ARC", "ZEA", "STG", "SZP", "SFL", "CAR", "AIT",
    ] {
        for (phi0, theta0) in [(0.0, 85.0), (0.0, 60.0), (20.0, 60.0), (-110.0, 35.0)] {
            for (system, system_name) in
                [(SkySystem::Icrs, "ICRS"), (SkySystem::Ecliptic, "ECLIPTIC")]
            {
                let test = format!("fiducial-{name}-{phi0}-{theta0}-{system_name}");
                checks.case(&test, |c| {
                    let mut cards = vec![
                        format!("CTYPE1  = 'RA---{name}'"),
                        format!("CTYPE2  = 'DEC--{name}'"),
                        "RADESYS = 'ICRS'".into(),
                        "CRPIX1  = 40.5".into(),
                        "CRPIX2  = 45.5".into(),
                        "CRVAL1  = 120.0".into(),
                        "CRVAL2  = 25.0".into(),
                        "CDELT1  = -0.1".into(),
                        "CDELT2  = 0.1".into(),
                        "PV1_0   = 1.0".into(),
                        format!("PV1_1   = {phi0:.1}"),
                        format!("PV1_2   = {theta0:.1}"),
                    ];
                    if name == "SZP" {
                        cards.push("PV2_1   = 2.0".into());
                    }
                    cards.push("LONPOLE = 180.0".into());
                    let dim = [100, 100];
                    let mut fs = read_cards(&cards)?;
                    set_sky_system(&mut fs, system)?;
                    c.check_write(&fs, &dim, false, TOL, PIXTOL)?;

                    // The default value of LONPOLE depends on the native
                    // longitude of the fiducial point. FITS-WCS paper II gives a
                    // different default to the FITS Standard if this is not zero,
                    // so the header must give a value.
                    if phi0 != 0.0
                        && let Some(mut fc) = write_header(&fs, &dim, false)?
                        && fc.test_fits(Some("LONPOLE"))? != Some(true)
                    {
                        c.fail("the header has no LONPOLE keyword");
                    }
                    Ok(())
                });
            }
        }
    }
    checks.finish();
}

/// Images of a cube with an extra pixel axis that has no effect on the world
/// coordinates. It has several pixels, or its length is not known. These must
/// not be written, since the matrix in the header would be singular, unless the
/// header shows that the axis has a single pixel.
#[test]
fn unused() {
    let mut checks = Checks::default();
    checks.case("unused-axis", |c| {
        c.check_refused(&image_with_unused_axis()?, &[40, 30, 50])
    });
    checks.case("unused-axis-length-unknown", |c| {
        c.check_refused(&image_with_unused_axis()?, &[40, 30, -1])
    });
    checks.case("unused-axis-beyond-naxis", |c| {
        let fs = image_with_unused_axis()?;
        c.check_write(&fs, &[40, 30, 0], false, TOL, PIXTOL)
    });
    checks.finish();
}

/// An image which has a third pixel axis that has no effect on the world
/// coordinates.
fn image_with_unused_axis() -> Outcome<FrameSet> {
    let whole = cube(3, false, "FREQ", "Hz", 1.42e9, 1.0e4)?;
    slice(&whole, 3, &[1, 2, 0], &[7.123, 12.456, 1.0])
}

/// Which headers show that a pixel axis with no NAXISi keyword has a single
/// pixel. An axis with an index larger than the value of NAXIS does, but only if
/// NAXIS gives the number of axes in the image. The header of a table does not
/// say how many axes an image that is stored in it has. A FITS-CLASS header
/// always describes three axes, whatever the value of NAXIS. The FrameSet
/// written is that of an image which has a third pixel axis that has no effect,
/// or that of a CLASS cube.
#[test]
fn naxis() {
    let headers: [(&str, Encoding, &[&str], usize); 7] = [
        (
            "naxis-two",
            Encoding::FitsWcs,
            &["NAXIS   = 2", "NAXIS1  = 40", "NAXIS2  = 30"],
            1,
        ),
        (
            "naxis-two-extension",
            Encoding::FitsWcs,
            &[
                "XTENSION= 'IMAGE   '",
                "NAXIS   = 2",
                "NAXIS1  = 40",
                "NAXIS2  = 30",
            ],
            1,
        ),
        (
            "naxis-absent",
            Encoding::FitsWcs,
            &["NAXIS1  = 40", "NAXIS2  = 30"],
            0,
        ),
        ("naxis-zero", Encoding::FitsWcs, &["NAXIS   = 0"], 0),
        (
            "naxis-three",
            Encoding::FitsWcs,
            &["NAXIS   = 3", "NAXIS1  = 40", "NAXIS2  = 30"],
            0,
        ),
        (
            "naxis-table",
            Encoding::FitsWcs,
            &[
                "XTENSION= 'BINTABLE'",
                "NAXIS   = 2",
                "NAXIS1  = 40",
                "NAXIS2  = 30",
            ],
            0,
        ),
        (
            "naxis-class",
            Encoding::FitsClass,
            &["NAXIS   = 1", "NAXIS1  = 1024"],
            1,
        ),
    ];
    let mut checks = Checks::default();
    for (test, encoding, cards, want) in headers {
        checks.case(test, |c| {
            let fs = if encoding == Encoding::FitsClass {
                let text = fixture("wcsconv/inputs/class-sfl.head")?;
                read(&mut FitsChan::from_header(&text)?)?
            } else {
                image_with_unused_axis()?
            };
            let mut fc = FitsChan::new()?;
            fc.set_encoding(encoding);
            for card in cards {
                fc.put_fits(card, false)?;
            }
            let written = fc.write(&AnyObject::FrameSet(fs))?;
            if written != want {
                let not = if want == 0 { " not" } else { "" };
                c.fail(&format!("the FrameSet should{not} be written"));
            }
            Ok(())
        });
    }
    checks.finish();
}

/// Images with a CAR projection and a distant reference pixel, so that the
/// native longitude (the longitude relative to that of the reference pixel) is
/// outside the range -180 to +180 degrees for which AST can use the projection.
/// The reference pixel has to be moved by a number of complete turns. The native
/// longitude may depend on any pixel axis, and any world axis may depend on the
/// same pixel axes. The reference point is on the equator, so the longitude and
/// latitude are the CRVAL values plus the change caused by the matrix.
#[test]
fn car() {
    type Image = (&'static str, [f64; 3], [[f64; 3]; 3]);
    let images: [Image; 5] = [
        (
            "car",
            [-500.0, 3.0, 5.0],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        ),
        (
            "car-tilted",
            [-500.0, 3.0, 5.0],
            [
                [0.984807753012208, -0.17364817766693, 0.0],
                [0.17364817766693, 0.984807753012208, 0.0],
                [0.0, 0.0, 1.0],
            ],
        ),
        (
            "car-transposed",
            [3.0, -500.0, 5.0],
            [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        ),
        (
            "car-axis3",
            [5.0, 3.0, -500.0],
            [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
        ),
        (
            "car-coupled",
            [-500.0, 3.0, 5.0],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.0, 1.0]],
        ),
    ];
    let ctype = ["RA---CAR", "DEC--CAR", "FREQ"];
    let crval = [200.0, 0.0, 1.4e9];
    let cdelt = [-0.5, 0.5, 1.0e4];
    let pixels = [[1.0, 1.0, 1.0], [20.0, 1.0, 7.0], [4.0, 20.0, 20.0]];

    let mut checks = Checks::default();
    for (test, crpix, pc) in images {
        for cd_matrix in [false, true] {
            checks.case(test, |c| {
                let mut cards = Vec::new();
                for j in 0..3 {
                    cards.push(format!("NAXIS{}  = 20", j + 1));
                    cards.push(format!("CTYPE{}  = '{}'", j + 1, ctype[j]));
                    cards.push(format!("CRPIX{}  = {}", j + 1, sig15(crpix[j])));
                    cards.push(format!("CRVAL{}  = {}", j + 1, sig15(crval[j])));
                    if !cd_matrix {
                        cards.push(format!("CDELT{}  = {}", j + 1, sig15(cdelt[j])));
                    }
                    for (k, element) in pc[j].into_iter().enumerate() {
                        let (name, value) = if cd_matrix {
                            ("CD", element * cdelt[j])
                        } else {
                            ("PC", element)
                        };
                        cards.push(format!("{name}{}_{}   = {}", j + 1, k + 1, sig15(value)));
                    }
                }
                cards.push("CUNIT3  = 'Hz'".into());
                let fs = read_cards(&cards)?;
                for pixel in pixels {
                    let want: [f64; 3] = std::array::from_fn(|j| {
                        (0..3).fold(crval[j], |sum, k| {
                            sum + cdelt[j] * pc[j][k] * (pixel[k] - crpix[k])
                        })
                    });
                    let got = fs.transform(&PointSet::from_rows([pixel]), true)?.point(0);
                    let dlon = within_a_turn(got[0] * 180.0 / PI - want[0]);
                    let dlat = got[1] * 180.0 / PI - want[1];
                    let close = dlon.abs() < 1.0e-9 && dlat.abs() < 1.0e-9;
                    if !close {
                        c.fail(&format!(
                            "the position is wrong by ({dlon:.2e},{dlat:.2e}) degrees"
                        ));
                    }
                    let dfreq = got[2] - want[2];
                    let close = dfreq.abs() < 1.0e-3;
                    if !close {
                        c.fail(&format!("the frequency is wrong by {dfreq:.2e} Hz"));
                    }
                }
                Ok(())
            });
        }
    }
    checks.finish();
}

/// An image with a CAR projection. `cdelt` is the pixel size in degrees, and
/// `angle` is the angle in degrees through which the image is rotated.
struct CarImage {
    name: &'static str,
    dim: [i32; 2],
    crpix: [f64; 2],
    cdelt: f64,
    angle: f64,
}

/// Images with a CAR projection, in a header that may not give the size of the
/// image. The reference pixel can be at the center of an image of the whole sky,
/// whose corners may be just outside the valid range of longitude, or a long way
/// from a small image, all of which is outside the range.
#[test]
fn carsize() {
    let image = |name, dim, crpix, cdelt, angle| CarImage {
        name,
        dim,
        crpix,
        cdelt,
        angle,
    };
    let images = [
        image("allsky", [360, 180], [180.5, 90.5], 1.0, 0.0),
        image("allsky-extra", [361, 181], [181.0, 91.0], 1.0, 0.0),
        image("allsky-offset", [360, 180], [181.0, 91.0], 1.0, 0.0),
        image(
            "allsky-chipass",
            [5401, 1741],
            [2701.0, 1351.0],
            1.0 / 15.0,
            0.0,
        ),
        image("allsky-tilted", [360, 180], [180.5, 90.5], 1.0, 1.0),
        image("allsky-tilted", [360, 180], [180.5, 90.5], 1.0, -1.0),
        image("allsky-diagonal", [361, 181], [181.0, 91.0], 1.0, 27.0),
        image("allsky-diagonal", [361, 181], [181.0, 91.0], 1.0, -27.0),
        image("allsky-turned", [181, 361], [91.0, 181.0], 1.0, 90.0),
        image("allsky-turned", [181, 361], [91.0, 181.0], 1.0, -90.0),
        image("partsky-turned", [100, 100], [61.4, 97.4], 2.0, -100.0),
        image("distant-left", [20, 20], [-500.0, 10.0], 0.5, 0.0),
        image("distant-right", [20, 20], [500.0, 10.0], 0.5, 0.0),
        image("distant-tilted", [20, 20], [500.0, 10.0], 0.5, 10.0),
        image("distant-tilted", [20, 20], [500.0, 10.0], 0.5, -10.0),
    ];

    // Use both directions of longitude, with and without the size of the image.
    let mut checks = Checks::default();
    for image in &images {
        for cdelt1 in [-image.cdelt, image.cdelt] {
            for sized in [true, false] {
                checks.case(image.name, |c| check_car_image(c, image, cdelt1, sized));
            }
        }
    }
    checks.finish();
}

/// Check the positions given by the header of an image with a CAR projection,
/// whose pixel size in longitude is `cdelt1`. The header gives the size of the
/// image if `sized` is true.
fn check_car_image(c: &mut Checks, image: &CarImage, cdelt1: f64, sized: bool) -> Outcome<()> {
    let CarImage {
        dim,
        crpix,
        cdelt,
        angle,
        ..
    } = *image;
    let crval1 = 200.0;
    let form = format!(
        "in the header {} NAXIS cards (CDELT1 = {cdelt1}, angle = {angle})",
        if sized { "with" } else { "without" }
    );
    let radians = angle * PI / 180.0;
    let (cosa, sina) = (radians.cos(), radians.sin());
    let mut cards = Vec::new();
    if sized {
        cards.push(format!("NAXIS1  = {}", dim[0]));
        cards.push(format!("NAXIS2  = {}", dim[1]));
    }
    cards.extend([
        "CTYPE1  = 'RA---CAR'".into(),
        "CTYPE2  = 'DEC--CAR'".into(),
        format!("CRPIX1  = {}", sig17(crpix[0])),
        format!("CRPIX2  = {}", sig17(crpix[1])),
        format!("CRVAL1  = {}", sig17(crval1)),
        "CRVAL2  = 0.0".into(),
        format!("CDELT1  = {}", sig17(cdelt1)),
        format!("CDELT2  = {}", sig17(cdelt)),
        format!("PC1_1   = {}", sig17(cosa)),
        format!("PC1_2   = {}", sig17(-sina)),
        format!("PC2_1   = {}", sig17(sina)),
        format!("PC2_2   = {}", sig17(cosa)),
    ]);
    let fs = read_cards(&cards).map_err(|e| format!("{e}, {form}"))?;

    // Check positions over the whole of the image, except for any that are not
    // in the same turn as its center, or are close to the edge of the map. The
    // first position is the center.
    let cells = (0..11 * 11).map(|j| [j % 11, j / 11].map(|n| (f64::from(n) + 0.5) / 11.0));
    let (mut bad, mut good) = (0, 0);
    let mut center = None;
    for [fx, fy] in std::iter::once([0.5, 0.5]).chain(cells) {
        let gx = 0.5 + f64::from(dim[0]) * fx;
        let gy = 0.5 + f64::from(dim[1]) * fy;
        let (dx, dy) = (gx - crpix[0], gy - crpix[1]);
        let x = cdelt1 * (cosa * dx - sina * dy);
        let y = cdelt * (sina * dx + cosa * dy);
        let center = *center.get_or_insert(360.0 * (x / 360.0).round_ties_even());
        if (x - center).abs() > 179.9 || y.abs() > 89.9 {
            continue;
        }
        let (lon, lat) = fs.tran2(&[gx], &[gy], true)?;
        let (lon, lat) = (lon[0], lat[0]);
        if lon != BAD_VALUE
            && lat != BAD_VALUE
            && within_a_turn(lon * 180.0 / PI - crval1 - x).abs() < 1.0e-9
            && (lat * 180.0 / PI - y).abs() < 1.0e-9
        {
            good += 1;
        } else {
            bad += 1;
        }
    }
    if bad > 0 || good == 0 {
        c.fail(&format!(
            "{bad} of {} positions are wrong {form}",
            bad + good
        ));
    }
    Ok(())
}
