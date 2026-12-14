// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The ASDF transforms that hold no other transform: scales, shifts, axis
//! permutations, constants, linear and planar functions, rotations, affine
//! transforms, the conversion between spherical and Cartesian coordinates,
//! and the sky projections.
//!
//! Each becomes the Mapping, or the chain of Mappings, that represents it in
//! AST.
//! ASDF gives angles in degrees where AST works in radians, so a rotation of
//! the sphere or a projection is wrapped in ZoomMaps that convert between
//! the two; those ZoomMaps allow the restricted simplification of a read to
//! merge them into their neighbours.

// C: yamlchan.c `ReadScale` (:10553), `ReadMultiplyScale` (:9221),
// `ReadShift` (:10882), `ReadRemapAxes` (:10019), `ReadConstant` (:8279),
// `ReadLinear1d` (:9133), `ReadPlanar2d` (:9542), `ReadRotate2d` (:10158),
// `ReadRotate3d` (:10239), `ReadRotateSequence3d` (:10429), `ReadAffine`
// (:7574), `ReadSphericalCartesian` (:11204) and `ReadSkyProjection`
// (:10949), with the helpers `GetChoice` (:4662) and `Deuler` (:2518).
// C passes the YamlChan to `ReadAffine` only for the array readers, which do
// not use it, so the port does not.
//
// C's constructors protect against bad arguments with errors of their own;
// where the Rust constructor's message is not C's, a helper here gives C's
// message for the arguments a document can reach (`zoom_map`, `series`,
// `check_ncoord`).
//
// Rotate3d and RotateSequence3d build `cm2 = CmpMap( cm, mm )` and then
// invert `cm` to use it again as the last component, so the component `cm2`
// shares keeps Invert 1 beside the InvA 0 `cm2` recorded. The port gives
// `cm2` an uninverted copy and then sets the copy's own Invert with
// `CmpMap::set_first_orientation`, giving C's shape (see the C-ARTIFACT note
// in `mappings/cmpmap.rs`).

use ndarray::Array2;

use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::fitschan::{FitsChan, chr_match};
use crate::frames::FrameRef;
use crate::keymap::{AstType, KeyMap};
use crate::mappings::simplify::flatten;
use crate::mappings::{
    CmpMap, Composition, DynMapping, Mapping, MatrixMap, PermMap, ShiftMap, SphMap, UnitMap,
    WcsMap, WcsProjection, WinMap, ZoomMap,
};
use crate::serial::AnyObject;
use crate::{Channel, erfa, math, pal};

use super::class::{
    NULL_TEXT, error_naming_class, get_asdf_class, get0_a, get0_c, get0_d, get0_i, get1_d, get1_i,
    is_a,
};
use super::values::{get_quantity_v, read_ndarray, read_sequence};
use super::{
    AsdfReader, DD2R, DR2D, MXDIM, c_dim, check_ncoord, expect_class, read_error, report_after,
};

/// The units of the angles at one end of a sky projection.
// C: UNIT_DEG and UNIT_RAD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AngleUnit {
    /// Degrees, as ASDF gives angles.
    Deg,
    /// Radians, as a WcsMap gives them.
    Rad,
}

/// The most angles a `rotate_sequence_3d` may hold.
// C: MXANG in ReadRotateSequence3d.
const MXANG: i32 = 100;

/// `result`, with the context C adds to an error of the reader of the ASDF
/// class `class`.
pub(super) fn in_context<T>(class: &str, result: AstResult<T>) -> AstResult<T> {
    result.map_err(|e| {
        e.with_context(format!(
            "Error occurred when reading an ASDF '{class}' object."
        ))
    })
}

/// A ZoomMap of `ncoord` coordinates and the factor `factor`, failing as C's
/// constructor fails for a factor of zero.
pub(super) fn zoom_map(ncoord: usize, factor: f64) -> AstResult<ZoomMap> {
    if factor == 0.0 {
        return Err(AstError::new(
            ErrorCode::Zoomi,
            "astInitZoomMap(ZoomMap): A zoom factor of zero is not allowed.",
        ));
    }
    ZoomMap::new(ncoord, factor)
}

/// The CmpMap applying `first` and then `second`, failing as C's
/// constructor fails when their numbers of coordinates differ.
pub(super) fn series(first: DynMapping, second: DynMapping) -> AstResult<CmpMap> {
    fits_in_series(first.nout(), second.nin())?;
    CmpMap::new(first, second, Composition::Series)
}

/// Check that a Mapping of `nout` outputs can be followed by one of `nin`
/// inputs, failing as C's CmpMap constructor fails when it cannot.
pub(super) fn fits_in_series(nout: usize, nin: usize) -> AstResult<()> {
    if nout != nin {
        return Err(AstError::new(
            ErrorCode::Innco,
            format!(
                "astInitCmpMap(CmpMap): The number of output coordinates per point ({nout}) for \
                 the first Mapping supplied does not match the number of input coordinates \
                 ({nin}) for the second Mapping."
            ),
        ));
    }
    Ok(())
}

/// The index, among the space-separated words of `options`, of the option
/// the string property `name` of `km` holds, ignoring case and trailing
/// white space; `def` if the property is absent and `usedef` is true.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if the property is absent and `usedef` is false, or
/// holds none of the options, and the errors of reading a string.
// C: GetChoice (:4662). Every option is compared, so the last that matches
// is the one returned.
fn get_choice(km: &KeyMap, name: &str, options: &str, usedef: bool, def: i32) -> AstResult<i32> {
    let Some(text) = get0_c(km, name, usedef, None)? else {
        return Ok(def);
    };
    let mut result = -1;
    for (i, word) in options.split_whitespace().enumerate() {
        if chr_match(word, &text) {
            result = i32::try_from(i).unwrap_or(i32::MAX);
        }
    }
    if result == -1 {
        return Err(error_naming_class(km, ErrorCode::Byaml, |class| {
            format!("Value '{text}' for item '{name}' in a '{class}' is not supported.")
        }));
    }
    Ok(result)
}

/// The ZoomMap of a 1-D `scale` or `multiplyscale` transform: its `factor`.
fn read_factor(km: &KeyMap) -> AstResult<DynMapping> {
    let factor = get0_d(km, "factor", false, BAD_VALUE)?;
    Ok(Box::new(zoom_map(1, factor)?))
}

/// The ZoomMap the ASDF `scale` transform `km` describes.
// C: ReadScale (:10553).
pub(super) fn read_scale(km: &KeyMap) -> AstResult<DynMapping> {
    in_context(
        "scale",
        expect_class(km, "scale", |class| {
            format!("Expected KeyMap to hold an ASDF scale but got a {class}")
        })
        .and_then(|()| read_factor(km)),
    )
}

/// The ZoomMap the ASDF `multiplyscale` transform `km` describes.
// C: ReadMultiplyScale (:9221).
pub(super) fn read_multiply_scale(km: &KeyMap) -> AstResult<DynMapping> {
    in_context(
        "multiply_scale",
        expect_class(km, "multiplyscale", |class| {
            format!("Expected KeyMap to hold an ASDF multiplyscale but got a {class}")
        })
        .and_then(|()| read_factor(km)),
    )
}

/// The 1-D ShiftMap the ASDF `shift` transform `km` describes.
// C: ReadShift (:10882).
pub(super) fn read_shift(km: &KeyMap) -> AstResult<DynMapping> {
    in_context("shift", read_shift_inner(km))
}

fn read_shift_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "shift", |class| {
        format!("Expected KeyMap to hold an ASDF shift but got a {class}")
    })?;
    let offset = get0_d(km, "offset", false, BAD_VALUE)?;
    Ok(Box::new(ShiftMap::new(vec![offset])?))
}

/// The PermMap the ASDF `remap_axes` transform `km` describes: each output
/// takes the input its `mapping` names, counting from zero.
///
/// The PermMap's inverse is the permutation's inverse when every input
/// feeds exactly one output, and otherwise gives bad values for the inputs.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if `km` is not a remap_axes or has no `mapping`,
///   and for an input index outside 0 to 9.
/// - [`ErrorCode::Badni`] for a negative `n_inputs`, or one above
///   [`MXAXES`](crate::constants::MXAXES).
// C: ReadRemapAxes (:10019), which records each output against its input in
// an array of MXDIM elements indexed by the input.
pub(super) fn read_remap_axes(km: &KeyMap) -> AstResult<DynMapping> {
    in_context("remap_axes", read_remap_axes_inner(km))
}

fn read_remap_axes_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "remap_axes", |class| {
        format!("Expected KeyMap to hold an ASDF remap_axes but got a {class}")
    })?;
    let mut nin = get0_i(km, "n_inputs", true, 0)?;
    let mapping = get1_i(km, "mapping", false, MXDIM as i32)?.unwrap_or_default();

    let mut ok = true;
    let mut maxin = 0;
    let mut inperm = [-1_i32; MXDIM];
    for (iout, &iin) in mapping.iter().enumerate() {
        let Some(slot) = usize::try_from(iin).ok().and_then(|i| inperm.get_mut(i)) else {
            return Err(error_naming_class(km, ErrorCode::Byaml, |class| {
                format!(
                    "Property 'mapping' in a '{class}' holds {iin}, which is not an input axis \
                     index from 0 to {}.",
                    MXDIM - 1
                )
            }));
        };
        maxin = maxin.max(iin);
        // `mapping` holds at most MXDIM values, so `iout` fits an `i32`, and
        // `iin`, an index into `inperm`, is below MXDIM, so `maxin + 1`
        // below cannot overflow.
        if *slot == -1 {
            *slot = iout as i32;
        } else {
            ok = false;
        }
    }

    if nin == 0 {
        nin = maxin + 1;
    } else if nin != maxin + 1 {
        ok = false;
    }
    // With `ok`, `nin` is one more than an index into `inperm`.
    if ok && inperm.iter().take(nin as usize).any(|&i| i == -1) {
        ok = false;
    }

    let nout = mapping.len();
    check_ncoord("PermMap", i64::from(nin), nout as i64)?;
    // `check_ncoord` refused a negative `nin`. With `ok`, `nin` is at most
    // MXDIM (above), so `inperm[..nin]` is in range.
    let nin = nin as usize;
    // C's PermMap arrays count from zero, the Rust ones from one.
    let outperm: Vec<i64> = mapping.iter().map(|&i| i64::from(i) + 1).collect();
    let map = if ok {
        let inperm: Vec<i64> = inperm[..nin].iter().map(|&i| i64::from(i) + 1).collect();
        PermMap::new(&inperm, &outperm, &[])?
    } else {
        PermMap::with_null_perms(nin, None, nout, Some(&outperm), &[])?
    };
    Ok(Box::new(map))
}

/// The PermMap the ASDF `constant` transform `km` describes: `dimensions`
/// inputs, which it ignores, and one output, the constant `value`.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if `km` is not a constant or lacks a property.
/// - [`ErrorCode::Nomem`] for negative `dimensions`, whose array C fails to
///   allocate.
/// - [`ErrorCode::Badni`] for `dimensions` above [`MXAXES`](crate::constants::MXAXES).
// C: ReadConstant (:8279).
pub(super) fn read_constant(km: &KeyMap) -> AstResult<DynMapping> {
    in_context("constant", read_constant_inner(km))
}

fn read_constant_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "constant", |class| {
        format!("Expected KeyMap to hold an ASDF constant but got a {class}")
    })?;
    let value = get0_d(km, "value", false, BAD_VALUE)?;
    let ndim = get0_i(km, "dimensions", false, 0)?;

    // C allocates `ndim` ints, a size that wraps for a negative `ndim`.
    if ndim < 0 {
        let size = (ndim as i64 as u64).wrapping_mul(size_of::<i32>() as u64);
        return Err(
            AstError::new(ErrorCode::Nomem, "malloc: Cannot allocate memory")
                .with_context(format!("Failed to allocate {size} bytes of memory.")),
        );
    }
    // C allocates the array before the PermMap refuses a number of inputs
    // over the limit; the port checks first, so as not to allocate it.
    check_ncoord("PermMap", i64::from(ndim), 1)?;
    // `ndim` is neither negative nor above MXAXES here.

    // Every input takes the value of an output that does not exist (bad),
    // and the one output takes the first constant.
    let inperm = vec![3_i64; ndim as usize];
    Ok(Box::new(PermMap::new(&inperm, &[-1], &[value])?))
}

/// The WinMap the ASDF `linear1d` transform `km` describes, `y = slope * x
/// + intercept`.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if `km` is not a linear1d, lacks a property, or has
/// a slope of zero.
// C: ReadLinear1d (:9133).
pub(super) fn read_linear1d(km: &KeyMap) -> AstResult<DynMapping> {
    in_context("linear1d", read_linear1d_inner(km))
}

fn read_linear1d_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "linear1d", |class| {
        format!("Expected KeyMap to hold an ASDF linear1d but got a {class}")
    })?;
    let slope = get0_d(km, "slope", false, BAD_VALUE)?;
    let intercept = get0_d(km, "intercept", false, BAD_VALUE)?;
    if slope == 0.0 {
        return Err(read_error(
            ErrorCode::Byaml,
            "Supplied ASDF 'linear1d' transform contained a slope of zero.",
        ));
    }
    // The window [0,1] maps onto [intercept, slope+intercept].
    let map = WinMap::from_corners(&[0.0], &[1.0], &[intercept], &[slope + intercept])?;
    Ok(Box::new(map))
}

/// The Mapping the ASDF `planar2d` transform `km` describes, `z = slope_x *
/// x + slope_y * y + intercept`: a MatrixMap of two inputs and one output,
/// then a ShiftMap.
// C: ReadPlanar2d (:9542).
pub(super) fn read_planar2d(km: &KeyMap) -> AstResult<DynMapping> {
    in_context("planar2d", read_planar2d_inner(km))
}

fn read_planar2d_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "planar2d", |class| {
        format!("Expected KeyMap to hold an ASDF planar2d but got a {class}")
    })?;
    let m = [
        get0_d(km, "slope_x", false, BAD_VALUE)?,
        get0_d(km, "slope_y", false, BAD_VALUE)?,
    ];
    let mm = matrix_map(1, 2, m.to_vec())?;
    let intercept = get0_d(km, "intercept", false, BAD_VALUE)?;
    let sm = ShiftMap::new(vec![intercept])?;
    Ok(Box::new(series(Box::new(mm), Box::new(sm))?))
}

/// The MatrixMap of `nout` outputs and `nin` inputs whose matrix is
/// `values`, row by row, an element that is not finite stored as bad.
///
/// # Errors
///
/// [`ErrorCode::Mtrmt`] if every element is bad, with C's message.
pub(super) fn matrix_map(nout: usize, nin: usize, values: Vec<f64>) -> AstResult<MatrixMap> {
    let values: Vec<f64> = values
        .into_iter()
        .map(|v| if v.is_finite() { v } else { BAD_VALUE })
        .collect();
    if values.iter().all(|&v| v == BAD_VALUE) {
        return Err(AstError::new(
            ErrorCode::Mtrmt,
            "astInitMatrixMap(MatrixMap): Supplied matrix contains only bad values.",
        ));
    }
    let matrix = Array2::from_shape_vec((nout, nin), values).map_err(|_| {
        read_error(
            ErrorCode::Inter,
            "A matrix has the wrong number of elements (internal AST programming error).",
        )
    })?;
    MatrixMap::new(matrix)
}

/// The MatrixMap the ASDF `rotate2d` transform `km` describes, a rotation
/// by `angle` degrees.
// C: ReadRotate2d (:10158).
pub(super) fn read_rotate2d(km: &KeyMap) -> AstResult<DynMapping> {
    in_context("rotate2d", read_rotate2d_inner(km))
}

fn read_rotate2d_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "rotate2d", |class| {
        format!("Expected KeyMap to hold an ASDF rotate2d but got a {class}")
    })?;
    let angle = get0_d(km, "angle", false, BAD_VALUE)? * DD2R;
    let (sinang, cosang) = math::sincos_as_c(angle);
    let mm = matrix_map(2, 2, vec![cosang, -sinang, sinang, cosang])?;
    Ok(Box::new(mm))
}

/// The Mapping that rotates the sphere by the Cartesian rotation `mm`: from
/// (longitude, latitude) in degrees to radians, to Cartesian coordinates,
/// through `mm`, and back.
// C: the chain ReadRotate3d and ReadRotateSequence3d build around their
// MatrixMap.
fn spherical_rotation(mm: DynMapping) -> AstResult<DynMapping> {
    let mut zm = zoom_map(2, DD2R)?;
    zm.set_allow_simplify(true);
    let mut sm = SphMap::new();
    sm.invert();
    let mut cm = series(Box::new(zm), Box::new(sm))?;
    let mut cm2 = series(Box::new(cm.clone()), mm)?;
    cm.invert();
    // C's `cm2` shares `cm`, which it then inverts.
    cm2.set_first_orientation(true);
    Ok(Box::new(series(Box::new(cm2), Box::new(cm))?))
}

/// The Mapping the ASDF `rotate3d` transform `km` describes: a rotation of
/// the sphere by the Euler angles `phi`, `theta` and `psi`, in degrees,
/// applied as its `direction` says.
///
/// A direction of `native2celestial` or `celestial2native` gives the
/// rotation of a FITS-WCS celestial projection with those angles as CRVAL1,
/// CRVAL2 and LONPOLE; any other direction names the axes of the three
/// rotations.
// C: ReadRotate3d (:10239).
pub(super) fn read_rotate3d(km: &KeyMap) -> AstResult<DynMapping> {
    in_context("rotate3d", read_rotate3d_inner(km))
}

fn read_rotate3d_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "rotate3d", |class| {
        format!("Expected KeyMap to hold an ASDF rotate3d but got a {class}")
    })?;
    let phi = get0_d(km, "phi", false, BAD_VALUE)?;
    let theta = get0_d(km, "theta", false, BAD_VALUE)?;
    let psi = get0_d(km, "psi", false, BAD_VALUE)?;
    let dir = get0_c(km, "direction", true, Some("native2celestial"))?.unwrap_or_default();

    let mm: DynMapping = if dir == "native2celestial" || dir == "celestial2native" {
        fits_rotation(phi, theta, psi, dir == "celestial2native")?
    } else {
        let matrix = pal::deuler(&dir, DD2R * phi, DD2R * theta, DD2R * psi);
        Box::new(matrix_map(3, 3, matrix.concat())?)
    };
    spherical_rotation(mm)
}

/// The rotation, native to celestial, of the FITS-WCS projection whose
/// CRVAL1, CRVAL2 and LONPOLE are `phi`, `theta` and `psi`, inverted if
/// `invert` is set: the MatrixMap between the two SphMaps at the end of the
/// Mapping a FitsChan reads, or a UnitMap where that Mapping ends at the
/// projection.
fn fits_rotation(phi: f64, theta: f64, psi: f64, invert: bool) -> AstResult<DynMapping> {
    let mut fc = FitsChan::new()?;
    fc.set_fits_f("CRPIX1", 0.0, "", false)?;
    fc.set_fits_f("CRPIX2", 0.0, "", false)?;
    fc.set_fits_f("CDELT1", 1.0, "", false)?;
    fc.set_fits_f("CDELT2", 1.0, "", false)?;
    fc.set_fits_s("CTYPE1", "RA---TAN", "", false)?;
    fc.set_fits_s("CTYPE2", "DEC--TAN", "", false)?;
    fc.set_fits_f("CRVAL1", phi, "", false)?;
    fc.set_fits_f("CRVAL2", theta, "", false)?;
    fc.set_fits_f("LONPOLE", psi, "", false)?;
    fc.clear_card()?;
    let fs = match fc.read()? {
        Some(AnyObject::FrameSet(fs)) => fs,
        // Port-only: these headers always give a FrameSet; C would ask a
        // null pointer for its Mapping.
        _ => {
            return Err(read_error(
                ErrorCode::Inter,
                "The FITS headers of a rotate3d gave no FrameSet (internal AST programming \
                 error).",
            ));
        }
    };
    let totmap = fs.mapping(FrameRef::Base, FrameRef::Current)?;
    let maplist = flatten(totmap.as_ref(), false, true)?;
    let n = maplist.len();
    let any = |i: usize| maplist[i].0.as_any();
    if n > 0 && any(n - 1).is::<WcsMap>() {
        Ok(Box::new(UnitMap::new(2)?))
    } else if n > 2
        && any(n - 1).is::<SphMap>()
        && any(n - 2).is::<MatrixMap>()
        && any(n - 3).is::<SphMap>()
    {
        let (map, _, own_invert) = &maplist[n - 2];
        let mut mm = map.clone_box();
        // The list holds the Mapping uninverted; C keeps its own Invert.
        if *own_invert {
            mm.invert();
        }
        if invert {
            mm.invert();
        }
        Ok(mm)
    } else {
        Err(read_error(
            ErrorCode::Inter,
            "unexpected rotate3d mapping sequence (internal AST programming error).",
        ))
    }
}

/// The rotation matrix of the rotations by `angles`, in radians, about the
/// axes the characters of `order` name: `X`, `Y` or `Z`, in either case, or
/// `1`, `2` or `3`.
///
/// A character naming no axis gives no rotation.
// C: Deuler (:2518), palDeuler for any number of rotations. Its caller has
// checked that `order` has one character per angle.
fn deuler(order: &str, angles: &[f64]) -> erfa::M3 {
    let mut rmat = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for (c, &angle) in order.bytes().zip(angles) {
        rmat = match c {
            b'X' | b'x' | b'1' => erfa::rx(angle, rmat),
            b'Y' | b'y' | b'2' => erfa::ry(angle, rmat),
            b'Z' | b'z' | b'3' => erfa::rz(angle, rmat),
            _ => rmat,
        };
    }
    rmat
}

/// The Mapping the ASDF `rotate_sequence_3d` transform `km` describes:
/// rotations by `angles`, in degrees, about the axes `axes_order` names,
/// applied to Cartesian coordinates if `rotation_type` is `cartesian` and
/// otherwise to (longitude, latitude) on the sphere.
// C: ReadRotateSequence3d (:10429).
pub(super) fn read_rotate_sequence_3d(km: &KeyMap) -> AstResult<DynMapping> {
    in_context("rotate_sequence_3d", read_rotate_sequence_3d_inner(km))
}

fn read_rotate_sequence_3d_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "rotate_sequence_3d", |class| {
        format!("Expected KeyMap to hold an ASDF rotate_sequence_3d but got a {class}")
    })?;
    let mut angles = get1_d(km, "angles", false, MXANG)?.unwrap_or_default();
    for angle in &mut angles {
        *angle *= DD2R;
    }
    let axes_order = get0_c(km, "axes_order", false, None)?.unwrap_or_default();
    if axes_order.len() != angles.len() {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "Expected {} characters in axes_order ('{axes_order}') but got {}.",
                angles.len(),
                // C's `int` of the string's length; it is only reported.
                axes_order.len() as i32
            ),
        ));
    }
    let matrix = deuler(&axes_order, &angles);
    let mm = matrix_map(3, 3, matrix.concat())?;
    if get_choice(km, "rotation_type", "cartesian spherical", true, 0)? == 0 {
        Ok(Box::new(mm))
    } else {
        spherical_rotation(Box::new(mm))
    }
}

/// The Mapping the ASDF `affine` transform `km` describes: its square
/// `matrix` and then its `translation`, simplified.
///
/// The matrix may be a quantity, whose unit is ignored, an ndarray, or a
/// sequence of sequences; the translation a quantity, an ndarray or a
/// sequence of numbers.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if `km` is not an affine, lacks a property, has a
/// matrix that is not square or a translation stored another way, and
/// [`ErrorCode::Innco`] if the translation's length is not the matrix's.
// C: ReadAffine (:7574).
pub(super) fn read_affine(r: &mut AsdfReader, km: &KeyMap) -> AstResult<DynMapping> {
    in_context("affine", read_affine_inner(r, km))
}

fn read_affine_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "affine", |class| {
        format!("Expected KeyMap to hold an ASDF affine but got a {class}")
    })?;

    let subkm = required(get0_a(km, "matrix", false, None)?)?;
    let matrix = if is_a(subkm, "quantity")? {
        get_quantity_v(km, "matrix", None, false, 2)?
    } else if is_a(subkm, "ndarray")? {
        Some(read_ndarray(subkm, 2)?)
    } else {
        Some(read_sequence(subkm, "matrix", 2)?)
    };
    // A bad scalar value gives no array, of no axes.
    let (values, dims) = matrix.map_or((Vec::new(), Vec::new()), |a| (a.values, a.dims));
    let ndim = dims.len();
    if ndim != 2 {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "The array inside an ASDF affine transform has {ndim} dimensions (must be 2)."
            ),
        ));
    }
    let (d0, d1) = (c_dim(dims[0]), c_dim(dims[1]));
    if d0 != d1 {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "The matrix inside an ASDF affine transform has dimensions ({d0},{d1}) - \
                 matrices must be square."
            ),
        ));
    }
    check_ncoord("MatrixMap", i64::from(d0), i64::from(d1))?;
    // `check_ncoord` refused a negative `d0`; `matrix_map` checks that the
    // values fill an `n` by `n` matrix, since the dimensions of a sequence
    // are C's wrapped counts and need not multiply to the number of values.
    let n = d0 as usize;
    let mm = matrix_map(n, n, values)?;

    let sm = if km.map_type("translation")? == AstType::Double {
        let trans = get1_d(km, "translation", false, MXDIM as i32)?.unwrap_or_default();
        ShiftMap::new(trans)?
    } else {
        let subkm = required(get0_a(km, "translation", false, None)?)?;
        let trans = if is_a(subkm, "quantity")? {
            get_quantity_v(km, "translation", None, false, 1)?
        } else if is_a(subkm, "ndarray")? {
            Some(read_ndarray(subkm, 1)?)
        } else {
            return Err(read_error(
                ErrorCode::Byaml,
                "The translation inside an ASDF affine transform is stored in an unsupported \
                 way.",
            ));
        };
        match trans {
            // A scalar has no first axis: C gives its ShiftMap no
            // coordinates.
            Some(t) if t.dims.is_empty() => ShiftMap::new(Vec::new())?,
            Some(t) => ShiftMap::new(t.values)?,
            // With no values C gives the ShiftMap the length of the
            // matrix's first axis, each shift bad.
            None => ShiftMap::new(vec![BAD_VALUE; n])?,
        }
    };

    let cm: DynMapping = Box::new(series(Box::new(mm), Box::new(sm))?);
    r.simplifying(km, cm.as_ref())?;
    cm.simplify()
}

/// The mapping a required property holds, which a getter asked to report
/// its absence never leaves absent.
// Port-only, for a state that cannot occur: every caller passes the result
// of `get0_a` with `usedef` false, which gives an error for an absent
// property as C's `Get0A` reports one when `usedef` is zero
// (yamlchan.c:3840, :3900-3906), so C has no absent value to handle.
pub(super) fn required(km: Option<&KeyMap>) -> AstResult<&KeyMap> {
    km.ok_or_else(|| {
        read_error(
            ErrorCode::Inter,
            "A required property is absent (internal AST programming error).",
        )
    })
}

/// The Mapping the gwcs `spherical_cartesian` transform `km` describes:
/// from (longitude, latitude) in degrees to Cartesian coordinates, or, for
/// a `transform_type` of `cartesian_to_spherical`, back.
// C: ReadSphericalCartesian (:11204).
pub(super) fn read_spherical_cartesian(km: &KeyMap) -> AstResult<DynMapping> {
    in_context("spherical_cartesian", read_spherical_cartesian_inner(km))
}

fn read_spherical_cartesian_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "spherical_cartesian", |class| {
        format!("Expected KeyMap to hold a gwcs spherical_cartesian but got a {class}")
    })?;
    let spherical_to_cartesian = get_choice(
        km,
        "transform_type",
        "spherical_to_cartesian cartesian_to_spherical",
        true,
        0,
    )? == 0;
    let mut sm = SphMap::new();
    let cm = if spherical_to_cartesian {
        sm.invert();
        let zm = zoom_map(2, DD2R)?;
        series(Box::new(zm), Box::new(sm))?
    } else {
        let zm = zoom_map(2, DR2D)?;
        series(Box::new(sm), Box::new(zm))?
    };
    Ok(Box::new(cm))
}

/// The Mapping the ASDF sky projection `km` describes: a WcsMap, from
/// (longitude, latitude) to projection-plane coordinates if its `direction`
/// is `sky2pix` and inverted if it is `pix2sky` (the default), with the
/// projection's parameters set on the latitude axis.
///
/// The WcsMap works in radians; a ZoomMap at either end where `in_unit` or
/// `out_unit` asks for degrees converts between the two.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if `km` is not a sky projection, is one of a class
/// written in other than lower case, or has a direction that is neither of
/// the two, and the errors of reading a parameter.
// C: ReadSkyProjection (:10949). C recognises each class by searching its
// name, in lower case, in the ASDF class, after testing that the mapping is
// a sky projection with a test that ignores case. The healpix classes are
// not sky projections by that test, so their branches are never reached.
pub(super) fn read_sky_projection(
    km: &KeyMap,
    in_unit: AngleUnit,
    out_unit: AngleUnit,
) -> AstResult<DynMapping> {
    in_context(
        "sky_projection",
        read_sky_projection_inner(km, in_unit, out_unit),
    )
}

fn read_sky_projection_inner(
    km: &KeyMap,
    in_unit: AngleUnit,
    out_unit: AngleUnit,
) -> AstResult<DynMapping> {
    expect_class(km, "skyprojection", |class| {
        format!("Expected KeyMap to hold an ASDF sky projection but got a {class}")
    })?;
    let km_class = get_asdf_class(km)?;
    let has = |name: &str| km_class.contains(&format!("/{name}-"));
    let d = |name: &str, def: f64| get0_d(km, name, true, def);

    // The parameters, from PV2_1 up, and the projection.
    let mut pv: Vec<f64> = Vec::new();
    let mut proj = None;
    if has("gnomonic") {
        proj = Some(WcsProjection::Tan);
    } else if has("airy") {
        proj = Some(WcsProjection::Air);
        pv = vec![d("theta_b", 90.0)?];
    } else if has("slant_orthographic") {
        proj = Some(WcsProjection::Sin);
        pv = vec![d("xi", 0.0)?, d("eta", 0.0)?];
    } else if has("slant_zenithal_perspective") {
        proj = Some(WcsProjection::Szp);
        pv = vec![d("mu", 0.0)?, d("phi0", 0.0)?, d("theta0", 90.0)?];
    } else if has("stereographic") {
        proj = Some(WcsProjection::Stg);
    } else if has("zenithal_equal_area") {
        proj = Some(WcsProjection::Zea);
    } else if has("zenithal_equidistant") {
        proj = Some(WcsProjection::Arc);
    } else if has("zenithal_perspective") {
        proj = Some(WcsProjection::Azp);
        pv = vec![d("mu", 0.0)?, d("gamma", 0.0)?];
    } else if has("healpix") {
        proj = Some(WcsProjection::Hpx);
        pv = vec![d("H", 4.0)?, d("X", 3.0)?];
    } else if has("healpix_polar") {
        proj = Some(WcsProjection::Xph);
    } else if is_a(km, "conic")? {
        // C reads the parameters whether or not it then recognises the
        // class, and reports an unrecognised class even after an error in
        // reading them.
        let params = d("sigma", 0.0).and_then(|sigma| Ok(vec![sigma, d("delta", 0.0)?]));
        proj = if has("conic_equal_area") {
            Some(WcsProjection::Coe)
        } else if has("conic_equidistant") {
            Some(WcsProjection::Cod)
        } else if has("conic_orthomorphic") {
            Some(WcsProjection::Coo)
        } else if has("conic_perspective") {
            Some(WcsProjection::Cop)
        } else {
            None
        };
        match (params, proj) {
            (Ok(params), _) => pv = params,
            (Err(err), Some(_)) => return Err(err),
            (Err(err), None) => {
                return Err(report_after(
                    err,
                    ErrorCode::Byaml,
                    &format!(
                        "astRead(YamlChan): Unsupported or illegal ASDF skyprojection class: \
                         {NULL_TEXT}"
                    ),
                ));
            }
        }
    } else if has("cylindrical_equal_area") {
        proj = Some(WcsProjection::Cea);
        pv = vec![d("lambda", 0.0)?];
    } else if has("cylindrical_perspective") {
        proj = Some(WcsProjection::Cyp);
        pv = vec![d("mu", 0.0)?, d("lambda", 0.0)?];
    } else if has("mercator") {
        proj = Some(WcsProjection::Mer);
    } else if has("plate_carree") {
        proj = Some(WcsProjection::Car);
    } else if has("bonne_equal_area") {
        proj = Some(WcsProjection::Bon);
        pv = vec![d("theta1", 0.0)?];
    } else if has("polyconic") {
        proj = Some(WcsProjection::Pco);
    } else if has("hammer_aitoff") {
        proj = Some(WcsProjection::Ait);
    } else if has("molleweide") {
        proj = Some(WcsProjection::Mol);
    } else if has("parabolic") {
        proj = Some(WcsProjection::Par);
    } else if has("sanson_flamsteed") {
        proj = Some(WcsProjection::Sfl);
    } else if has("cobe_quad_spherical_cube") {
        proj = Some(WcsProjection::Csc);
    } else if has("quad_spherical_cube") {
        proj = Some(WcsProjection::Qsc);
    } else if has("tangential_spherical_cube") {
        proj = Some(WcsProjection::Tsc);
    }
    let Some(proj) = proj else {
        return Err(error_naming_class(km, ErrorCode::Byaml, |class| {
            format!("Unsupported or illegal ASDF skyprojection class: {class}")
        }));
    };

    let mut wcsmap = WcsMap::new(2, proj, 1, 2)?;
    for (i, &value) in pv.iter().enumerate() {
        if value != BAD_VALUE {
            wcsmap.set_pv(2, i + 1, value)?;
        }
    }

    // The WcsMap goes from the sky to the projection plane.
    let dir = get0_c(km, "direction", true, Some("pix2sky"))?.unwrap_or_default();
    if chr_match(&dir, "pix2sky") {
        wcsmap.invert();
    } else if !chr_match(&dir, "sky2pix") {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "Found 'direction: {dir}' in a {km_class}. Direction should be 'pix2sky' or \
                 'sky2pix'."
            ),
        ));
    }

    let mut result: DynMapping = Box::new(wcsmap);
    if in_unit == AngleUnit::Deg {
        let mut zm = zoom_map(2, DD2R)?;
        zm.set_allow_simplify(true);
        result = Box::new(series(Box::new(zm), result)?);
    }
    if out_unit == AngleUnit::Deg {
        let mut zm = zoom_map(2, DR2D)?;
        zm.set_allow_simplify(true);
        result = Box::new(series(result, Box::new(zm))?);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{sub, tree};
    use super::*;

    #[test]
    fn deuler_ignores_characters_naming_no_axis() {
        // Each character takes the angle at its own position, so the angle
        // beside a character naming no axis is skipped.
        assert_eq!(deuler("x?z", &[0.1, 0.2, 0.3]), deuler("xz", &[0.1, 0.3]));
        assert_eq!(deuler("X2", &[0.1, 0.2]), deuler("xy", &[0.1, 0.2]));
    }

    #[test]
    fn a_zero_scale_is_refused_as_a_zoom_map_refuses_it() {
        let km = tree("t: !s!asdf/transform/scale-1.2.0 {factor: 0.0}");
        let err = read_scale(sub(&km, "t")).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Zoomi);
        assert_eq!(
            err.message(),
            "astInitZoomMap(ZoomMap): A zoom factor of zero is not allowed."
        );
        assert_eq!(
            err.context(),
            ["Error occurred when reading an ASDF 'scale' object."]
        );
    }

    #[test]
    fn an_unknown_choice_is_refused() {
        let km = tree("t: !s!asdf/transform/rotate_sequence_3d-1.0.0 {rotation_type: polar}");
        let err = get_choice(
            sub(&km, "t"),
            "rotation_type",
            "cartesian spherical",
            true,
            0,
        )
        .unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Value 'polar' for item 'rotation_type' in a \
             'asdf/transform/rotate_sequence_3d-1.0.0' is not supported."
        );
        assert_eq!(
            get_choice(sub(&km, "t"), "absent", "cartesian spherical", true, 7).unwrap(),
            7
        );
        let km =
            tree("t: !s!asdf/transform/rotate_sequence_3d-1.0.0 {rotation_type: 'Spherical '}");
        assert_eq!(
            get_choice(
                sub(&km, "t"),
                "rotation_type",
                "cartesian spherical",
                true,
                0
            )
            .unwrap(),
            1
        );
    }

    #[test]
    fn a_negative_constant_dimension_fails_as_c_fails_to_allocate() {
        let km = tree("t: !s!asdf/transform/constant-1.4.0 {value: 1.0, dimensions: -1}");
        let err = read_constant(sub(&km, "t")).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Nomem);
        assert_eq!(err.message(), "malloc: Cannot allocate memory");
        assert_eq!(
            err.context(),
            [
                "Failed to allocate 18446744073709551612 bytes of memory.",
                "Error occurred when reading an ASDF 'constant' object.",
            ]
        );
    }

    #[test]
    fn a_remap_index_outside_the_array_is_refused() {
        for index in ["-1", "10"] {
            let km = tree(&format!(
                "t: !s!asdf/transform/remap_axes-1.3.0 {{mapping: [0, {index}]}}"
            ));
            let err = read_remap_axes(sub(&km, "t")).unwrap_err();
            assert_eq!(err.code(), ErrorCode::Byaml);
            assert_eq!(
                err.message(),
                format!(
                    "astRead(YamlChan): Property 'mapping' in a 'asdf/transform/remap_axes-1.3.0' \
                     holds {index}, which is not an input axis index from 0 to 9."
                )
            );
            assert_eq!(
                err.context(),
                ["Error occurred when reading an ASDF 'remap_axes' object."]
            );
        }
    }

    /// The affine `t` of the matrix [[0.6, -0.8], [0.8, 0.6]] and the
    /// translation `translation`.
    fn affine(translation: &str) -> KeyMap {
        tree(&format!(
            "t: !s!asdf/transform/affine-1.3.0 {{matrix: !s!asdf/core/ndarray-1.0.0 \
             {{data: [[0.6, -0.8], [0.8, 0.6]]}}, translation: {translation}}}"
        ))
    }

    #[test]
    fn a_scalar_affine_translation_has_no_coordinates() {
        let km = affine("!s!asdf/unit/quantity-1.1.0 {value: 3.0, unit: m}");
        let err = read_affine(&mut AsdfReader::new(false), sub(&km, "t")).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Innco);
        assert_eq!(
            err.message(),
            "astInitCmpMap(CmpMap): The number of output coordinates per point (2) for the \
             first Mapping supplied does not match the number of input coordinates (0) for \
             the second Mapping."
        );
    }

    #[test]
    fn a_bad_affine_translation_shifts_each_axis_to_bad() {
        let km = affine("!s!asdf/unit/quantity-1.1.0 {value: -1.7976931348623157e+308, unit: m}");
        let map = read_affine(&mut AsdfReader::new(false), sub(&km, "t")).unwrap();
        assert_eq!((map.nin(), map.nout()), (2, 2));
        let (x, y) = map.tran2(&[1.0], &[0.0], true).unwrap();
        assert_eq!((x[0], y[0]), (BAD_VALUE, BAD_VALUE));
    }

    #[test]
    fn a_projection_class_in_capitals_is_unsupported() {
        let km = tree("t: !<tag:stsci.edu:asdf/transform/GNOMONIC-1.2.0> {}");
        let err = read_sky_projection(sub(&km, "t"), AngleUnit::Rad, AngleUnit::Rad).unwrap_err();
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Unsupported or illegal ASDF skyprojection class: \
             asdf/transform/GNOMONIC-1.2.0"
        );
    }
}
