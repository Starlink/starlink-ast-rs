// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The ASDF transforms read as a stand-in Mapping: `divide` and
//! `fitswcs_imaging`.
//!
//! AST has no Mapping that divides one transform by another, or that is a
//! FITS-WCS imaging projection with its parameters, so each is read as a
//! compound Mapping that does the same, and the transform's own description
//! is kept in the Mapping's associated KeyMap under the key `PROXY_TYPE` and
//! the keys of its parameters, from which a writer can give back the
//! transform rather than the Mappings that stand in for it.
//!
//! A `divide` of transforms A and B copies its inputs to both, applies the
//! two in parallel, interleaves their outputs and divides each output of A
//! by the matching output of B with a MathMap; A and B are kept as
//! `DIVIDE_MAPA` and `DIVIDE_MAPB`.
//! A `fitswcs_imaging` subtracts `crpix`, applies `pc` and `cdelt`, projects
//! with its sky projection and rotates to `crval`, the native longitude of
//! the celestial pole being 180 degrees; the simplified Mapping carries the
//! Ident `fitswcs_imaging`, which keeps it whole when the Mapping that holds
//! it is simplified, and its parameters are kept as `FITSWCS_CRPIX`,
//! `FITSWCS_CRVAL`, `FITSWCS_CDELT`, `FITSWCS_PC` and `FITSWCS_PROJ`.

// C: yamlchan.c `ReadDivide` (:8470) and `ReadFitswcsImaging` (:11406).
//
// C stores the operands in the KeyMap by reference, shared with the CmpMap
// that applies them; the port stores copies, which are never changed through
// the KeyMap, so the two cannot be told apart. The copies count towards the
// size of the Mapping (`Size::holding`), as the walks that copy, drop and
// dump it visit them.

use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::KeyMap;
use crate::keymap::assoc::HasAssocKeyMap;
use crate::mappings::{
    CmpMap, Composition, DynMapping, Mapping, MathMap, MatrixMap, PermMap, ShiftMap, SphMap,
    ZoomMap,
};
use crate::pal;
use crate::serial::AnyObject;

use super::class::{get0_a, get1_a};
use super::simple::{
    AngleUnit, fits_in_series, in_context, matrix_map, read_sky_projection, required, series,
};
use super::values::read_ndarray;
use super::{AsdfReader, DD2R, DR2D, Nested, Size, expect_class, read_error, read_transform};

/// The function a `divide` applies to each pair of outputs, and its inverse,
/// which is not defined.
// C: DIVIDE_1D_FWD and DIVIDE_1D_INV.
const DIVIDE_1D_FWD: [&str; 1] = ["q=p/r"];
const DIVIDE_1D_INV: [&str; 2] = ["p", "r"];

/// The Ident of the Mapping a `fitswcs_imaging` is read as.
// C: FITSWCS_IDENT.
const FITSWCS_IDENT: &str = "fitswcs_imaging";

/// `pi / 2`.
// C: AST__DPIBY2.
const DPIBY2: f64 = std::f64::consts::FRAC_PI_2;

/// The Mapping the ASDF `divide` transform `km` describes: the outputs of
/// its first transform divided by those of its second, both applied to the
/// same inputs.
// C: ReadDivide (:8470). C reports the wrong length of `forward` and then
// carries on with the status set, which adds no other message; the port
// returns there.
pub(super) fn read_divide(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    in_context("divide", read_divide_inner(r, km))
}

fn read_divide_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    let (mapa, mapb) = tri!(divide_operands(km));
    let mapa = tri!(read_transform(r, mapa));
    let mapb = tri!(read_transform(r, mapb));
    divided(mapa, mapb)
}

/// The two transforms of the `forward` property of the `divide` `km`.
#[inline(never)]
fn divide_operands(km: &KeyMap) -> AstResult<(&KeyMap, &KeyMap)> {
    expect_class(km, "divide", |class| {
        format!("Expected KeyMap to hold an ASDF divide but got a {class}")
    })?;
    let n = km.map_length("forward")?;
    if n != 2 {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!("ASDF divide transform must have exactly 2 entries in 'forward' (got {n})."),
        ));
    }
    let maps = get1_a(km, "forward", false, 2)?.unwrap_or_default();
    match maps[..] {
        [a, b] => Ok((a, b)),
        // Port-only, for a state that cannot occur: `forward` has been found
        // to hold two values, and `get1_a`, asked for two, gives both or an
        // error, as C's `Get1A` fills both elements of `map_kms` or reports
        // an error (yamlchan.c:8521-8529, :4283-4292).
        _ => Err(read_error(
            ErrorCode::Inter,
            "A divide's 'forward' property does not hold two transforms (internal AST \
             programming error).",
        )),
    }
}

/// The Mapping that divides the outputs of `mapa` by those of `mapb`, with
/// the two kept in its associated KeyMap.
#[inline(never)]
fn divided(mapa: Nested, mapb: Nested) -> AstResult<Nested> {
    let nin = mapa.map.nin();
    let nout = mapa.map.nout();
    if nout == 0 {
        return Err(read_error(
            ErrorCode::Byaml,
            "ASDF divide transform has no outputs to divide (its first transform has none).",
        ));
    }

    // The checks C's CmpMap constructor makes, in the order it builds the
    // CmpMaps: the copied inputs into the two transforms, then their outputs
    // into the interleaving PermMap. The division takes the interleaved pairs
    // whatever they are.
    fits_in_series(2 * nin, mapa.map.nin() + mapb.map.nin())?;
    fits_in_series(mapa.map.nout() + mapb.map.nout(), 2 * nout)?;

    // The size of the result, checked before the operands are copied into
    // its KeyMap: the fork, the two transforms beside each other, the
    // interleaving and the divisions in series, and the copies.
    let mut division = Size::ONE;
    for _ in 1..nout {
        division = Size::wrap(division, Size::ONE)?;
    }
    let size = Size::wrap(
        Size::wrap(
            Size::wrap(Size::ONE, Size::wrap(mapa.size, mapb.size)?)?,
            Size::ONE,
        )?,
        division,
    )?
    .holding(&[mapa.size, mapb.size])?;

    let copies = (
        AnyObject::from_mapping(mapa.map.as_ref()),
        AnyObject::from_mapping(mapb.map.as_ref()),
    );
    // Port-only, for a state that cannot occur: C stores any Object in a
    // KeyMap (yamlchan.c:8451-8452), and `AnyObject::from_mapping` wraps
    // every Mapping but one of a class defined outside this library, which
    // no transform reader builds.
    let (Some(copy_a), Some(copy_b)) = copies else {
        return Err(read_error(
            ErrorCode::Inter,
            "A divide's transform cannot be stored in a KeyMap (internal AST programming \
             error).",
        ));
    };

    // Each input is copied to two, the first copy of each feeding A and the
    // second B.
    let fork_perm: Vec<i64> = (1..=nin as i64).chain(1..=nin as i64).collect();
    let forkmap = PermMap::with_null_perms(nin, None, 2 * nin, Some(&fork_perm), &[])?;
    let abmap = CmpMap::new(mapa.map, mapb.map, Composition::Parallel)?;
    // Output i of A and output i of B become the pair 2i, 2i + 1.
    let intrlv_perm: Vec<i64> = (1..=nout as i64)
        .flat_map(|i| [i, i + nout as i64])
        .collect();
    let intrlvmap = PermMap::with_null_perms(2 * nout, None, 2 * nout, Some(&intrlv_perm), &[])?;
    let mut divmap: DynMapping = Box::new(division_map()?);
    for _ in 1..nout {
        divmap = Box::new(CmpMap::new(
            divmap,
            Box::new(division_map()?),
            Composition::Parallel,
        )?);
    }
    let t1 = series(Box::new(forkmap), Box::new(abmap))?;
    let t2 = series(Box::new(t1), Box::new(intrlvmap))?;
    let mut result: DynMapping = Box::new(series(Box::new(t2), divmap)?);

    let pkm = result.assoc_keymap_mut().get_or_create();
    pkm.put_0c("PROXY_TYPE", "divide", None)?;
    pkm.put_0a("DIVIDE_MAPA", copy_a, None)?;
    pkm.put_0a("DIVIDE_MAPB", copy_b, None)?;
    Ok(Nested { map: result, size })
}

/// The MathMap that divides its first input by its second, simplified with
/// no other MathMap.
pub(super) fn division_map() -> AstResult<MathMap> {
    let mut mm = MathMap::new(2, 1, &DIVIDE_1D_FWD, &DIVIDE_1D_INV)?;
    mm.set_simp_fi(false);
    mm.set_simp_if(false);
    Ok(mm)
}

/// The Mapping the gwcs `fitswcs_imaging` transform `km` describes: the
/// FITS-WCS celestial transformation from pixel coordinates to longitude and
/// latitude in degrees, with the parameters kept in its associated KeyMap.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if `km` is not a `fitswcs_imaging`, if `crpix`,
///   `crval` or `cdelt` is not an array of two values, or `pc` not a 2x2
///   matrix, and for the errors of reading each and the projection.
/// - [`ErrorCode::Mtrmt`] if `pc` or `cdelt` holds only bad values.
// C: ReadFitswcsImaging (:11406). A KeyMap of another class gives C's error
// without the context of the reader, as C returns before adding it.
pub(super) fn read_fitswcs_imaging(r: &mut AsdfReader, km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "fitswcs_imaging", |class| {
        format!("Expected KeyMap to hold an ASDF fitswcs_imaging transform but got a {class}")
    })?;
    in_context("fitswcs_imaging", read_fitswcs_imaging_inner(r, km))
}

fn read_fitswcs_imaging_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<DynMapping> {
    let crpix = fitswcs_vector(km, "crpix")?;
    let crval = fitswcs_vector(km, "crval")?;
    let cdelt = fitswcs_vector(km, "cdelt")?;
    let pc = read_ndarray(property(km, "pc")?, 2)?;
    if pc.dims != [2, 2] {
        return Err(read_error(
            ErrorCode::Byaml,
            "'pc' in an ASDF fitswcs_imaging transform must be a 2x2 matrix.",
        ));
    }

    let shift = ShiftMap::new(vec![-crpix[0], -crpix[1]])?;
    let pcmap = matrix_map(2, 2, pc.values.clone())?;
    let scale = diagonal_matrix_map(&cdelt)?;
    let proj = read_sky_projection(property(km, "projection")?, AngleUnit::Rad, AngleUnit::Rad)?;

    // The rotation from native spherical coordinates to celestial ones, the
    // ZXZ Euler rotation of GWCS's RotateNative2Celestial with the native
    // longitude of the celestial pole at 180 degrees.
    let phi = DPIBY2;
    let theta = (crval[1] * DD2R) - DPIBY2;
    let psi = -(DPIBY2 + (crval[0] * DD2R));
    let n2cmat = pal::deuler("ZXZ", phi, theta, psi);

    let zmin = ZoomMap::new(2, DD2R)?;
    let mut sphinv = SphMap::new();
    sphinv.invert();
    let n2cmap = matrix_map(3, 3, n2cmat.concat())?;
    let sphfwd = SphMap::new();
    let zmout = ZoomMap::new(2, DR2D)?;
    let rot = series(Box::new(sphinv), Box::new(n2cmap))?;
    let rot = series(Box::new(rot), Box::new(sphfwd))?;
    let rot = series(Box::new(rot), Box::new(zmout))?;

    // Port-only, for a state that cannot occur: C stores the projection
    // Mapping in a KeyMap whatever it is (yamlchan.c:11452), and
    // `AnyObject::from_mapping` wraps every Mapping but one of a class
    // defined outside this library, which `read_sky_projection` never builds.
    let proj_copy = AnyObject::from_mapping(proj.as_ref()).ok_or_else(|| {
        read_error(
            ErrorCode::Inter,
            "A sky projection cannot be stored in a KeyMap (internal AST programming error).",
        )
    })?;
    let result = series(Box::new(shift), Box::new(pcmap))?;
    let result = series(Box::new(result), Box::new(scale))?;
    let result = series(Box::new(result), Box::new(zmin))?;
    let result = series(Box::new(result), proj)?;
    let result: DynMapping = Box::new(series(Box::new(result), Box::new(rot))?);
    r.simplifying(km, result.as_ref())?;
    let mut result = result.simplify()?;

    let pkm = result.assoc_keymap_mut().get_or_create();
    pkm.put_0c("PROXY_TYPE", "fitswcs_imaging", None)?;
    pkm.put_1d("FITSWCS_CRPIX", &crpix, None)?;
    pkm.put_1d("FITSWCS_CRVAL", &crval, None)?;
    pkm.put_1d("FITSWCS_CDELT", &cdelt, None)?;
    pkm.put_1d("FITSWCS_PC", &pc.values, None)?;
    pkm.put_0a("FITSWCS_PROJ", proj_copy, None)?;
    result.set_ident(FITSWCS_IDENT);
    Ok(result)
}

/// The mapping held as the property `name` of `km`, which must be there.
fn property<'k>(km: &'k KeyMap, name: &str) -> AstResult<&'k KeyMap> {
    required(get0_a(km, name, false, None)?)
}

/// The two values of the ndarray held as the property `name` (`crpix`,
/// `crval` or `cdelt`) of the `fitswcs_imaging` `km`.
fn fitswcs_vector(km: &KeyMap, name: &str) -> AstResult<Vec<f64>> {
    let array = read_ndarray(property(km, name)?, 1)?;
    // C tests the length of the first axis, which a read array of one axis
    // always has.
    if array.dims.first() != Some(&2) {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "'{name}' in an ASDF fitswcs_imaging transform must be a 1-D array of length 2."
            ),
        ));
    }
    Ok(array.values)
}

/// The diagonal 2x2 MatrixMap whose diagonal is `diag`, an element that is
/// not finite stored as bad.
///
/// # Errors
///
/// [`ErrorCode::Mtrmt`] if every element is bad, with C's message.
fn diagonal_matrix_map(diag: &[f64]) -> AstResult<MatrixMap> {
    if diag
        .iter()
        .all(|&v| !v.is_finite() || v == crate::constants::BAD_VALUE)
    {
        return Err(AstError::new(
            ErrorCode::Mtrmt,
            "astInitMatrixMap(MatrixMap): Supplied matrix contains only bad values.",
        ));
    }
    MatrixMap::diagonal(2, 2, diag)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{sub, tree};
    use super::*;

    /// The size a divide reader gives its result is the size a walk of the
    /// result finds, the copies of the operands in its KeyMap included.
    #[test]
    fn a_divide_is_as_large_as_a_walk_of_it_finds() {
        let shift = "!s!asdf/transform/shift-1.2.0 {offset: 1.0}";
        let compose =
            format!("!s!asdf/transform/compose-1.2.0 {{forward: [{shift}, {shift}, {shift}]}}");
        let concat =
            format!("!s!asdf/transform/concatenate-1.2.0 {{forward: [{compose}, {shift}]}}");
        let inner = format!("!s!asdf/transform/divide-1.2.0 {{forward: [{concat}, {concat}]}}");
        let outer = format!("!s!asdf/transform/divide-1.2.0 {{forward: [{inner}, {concat}]}}");
        for text in [inner, outer] {
            let km = tree(&format!("t: {text}"));
            let mut r = AsdfReader::new(false);
            let nested = read_divide(&mut r, sub(&km, "t")).unwrap();
            assert_eq!(nested.size, Size::of(nested.map.as_ref()), "{text}");
        }
    }
}
