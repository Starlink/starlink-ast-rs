// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The writers of single ASDF objects from the values that describe them:
//! the transforms, given their properties rather than a Mapping, and the
//! arrays, quantities, times and places the frames hold.
//!
//! The transforms that hold other transforms (`compose`, `concatenate`,
//! `divide`) are given each as a Mapping, which they write with the writer
//! of a Mapping, or as the KeyMap of a transform already written.
//! A writer whose transform holds one that ASDF cannot hold gives `None`.

// C: yamlchan.c at f5ba2a05: `WriteAsdfAffine` (:15643), `WriteAsdfCompose`
// (:15970), `WriteAsdfConcatenate` (:16077), `WriteAsdfConstant` (:16199),
// `WriteAsdfEarthLocation` (:16270), `WriteAsdfIdentity` (:16471),
// `WriteAsdfNdArray` (:16538), `WriteAsdfPolynomial` (:16641),
// `WriteAsdfProjection` (:16863), `WriteAsdfQuantity` (:16953),
// `WriteAsdfRemapAxes` (:17027), `WriteAsdfRotate3d` (:17103),
// `WriteAsdfScale` (:17176), `WriteAsdfShift` (:17241), `WriteAsdfTime`
// (:17421), `WcsMapAsdfClass` (:19053), `WriteAsdfFitswcsImaging` (:20653),
// `WriteAsdfDivide` (:20760) and `WriteAsdfSphericalCartesian` (:20869).
//
// C's `astOK` checks become `?`: an error ends the write at once. C's checks
// of an argument that is neither a Mapping nor a KeyMap (`WriteAsdfCompose`,
// `WriteAsdfConcatenate`) have no counterpart, since a `Part` is one or the
// other.

use super::tree::{
    start_asdf_keymap, start_asdf_transform, store_0c, store_0d, store_0i, store_1d, store_1i,
    store_keymap, tags,
};
use super::{Ahead, Inverse, MapRef, Part, Proxy, Tree, Writer};
use crate::channel::yamlchan::emit::YAMLSEQ;
use crate::constants::{BAD_VALUE, MAX_YAML_WRITE_POLYNOMIAL_VALUES};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::{KeyMap, SortBy};
use crate::mappings::{Mapping, PolyTerm, WcsMap, WcsProjection};
use crate::serial::AnyObject;

/// The names the C library gives the scalings between radians and degrees,
/// which a `concatenate` so named passes on to the transforms it holds.
// C: the names `AddR2D` gives its ZoomMaps.
const R2D_NAMES: [&str; 2] = ["AST__DR2D", "AST__DD2R"];

/// An internal error of a writer.
fn internal(what: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!("astWrite(YamlChan): {what} (internal AST programming error)."),
    )
}

/// `km` as an entry value.
fn object(km: Tree) -> Option<AnyObject> {
    Some(AnyObject::KeyMap(km))
}

/// Store the transforms `km0` and `km1` as the `forward` list of `ret`.
///
/// The writers of a `compose`, a `concatenate` and a `divide` recurse
/// through the transforms they hold, and the list is built from two
/// Objects, each over a kilobyte, so it is built here, outside their stack
/// frames.
#[inline(never)]
fn store_forward(ret: &mut KeyMap, km0: Tree, km1: Tree) -> AstResult<()> {
    ret.put_1a("forward", vec![object(km0), object(km1)], None)
}

/// The transform tagged `tag` whose `forward` list is `km0` and `km1`, with
/// the custom inverse `mapinv` and the name `name` if given, or `None` if
/// either is `None`: the end of [`write_asdf_compose`] and
/// [`write_asdf_concatenate`].
///
/// Those two recurse through the transforms they hold, so the rest is done
/// here, outside their stack frames.
#[inline(never)]
fn finish_pair(
    w: &mut Writer,
    tag: &str,
    km0: Option<Tree>,
    km1: Option<Tree>,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let (Some(km0), Some(km1)) = (km0, km1) else {
        return Ok(None);
    };
    let mut ret = start_asdf_transform(w, Some(tag), name, mapinv)?;
    if let Some(ret) = ret.as_deref_mut() {
        store_forward(ret, km0, km1)?;
    }
    Ok(ret)
}

/// The KeyMap of `part`: the KeyMap given, or the transform of the Mapping
/// given, named `name` if a name is given.
fn part_keymap(w: &mut Writer, part: Part<'_>, name: Option<&str>) -> AstResult<Option<Tree>> {
    match part {
        Part::KeyMap(km) => Ok(Some(km)),
        Part::Mapping(map) => w.write_mapping(map, None, name),
        Part::Written(ahead) => Ahead::transform(ahead, w, name),
    }
}

/// The first `n` of `vals`.
fn first(vals: &[f64], n: usize) -> AstResult<&[f64]> {
    vals.get(..n)
        .ok_or_else(|| internal("too few values for an ASDF ndarray"))
}

/// An ASDF `ndarray` of `ndim` dimensions holding `vals`: a number for
/// `ndim` 0, a list of `dims[0]` numbers for `ndim` 1, and for `ndim` 2 a
/// list of `dims[1]` rows of `dims[0]` numbers each.
///
/// A row of one number, or a list of one, is a sequence of one number.
///
/// # Errors
///
/// [`ErrorCode::Inter`] if `ndim` is not 0, 1 or 2.
// C: WriteAsdfNdArray (:16538).
pub(super) fn write_asdf_ndarray(ndim: i32, dims: &[usize], vals: &[f64]) -> AstResult<Tree> {
    let mut ret = start_asdf_keymap(Some(tags::NDARRAY), false)?;
    let dim = |i: usize| {
        dims.get(i)
            .copied()
            .ok_or_else(|| internal("too few dimensions for an ASDF ndarray"))
    };
    match ndim {
        2 => {
            let (ncol, nrow) = (dim(0)?, dim(1)?);
            let mut km = start_asdf_keymap(None, true)?;
            let vals = first(vals, ncol * nrow)?;
            for irow in 0..nrow {
                let row = &vals[irow * ncol..(irow + 1) * ncol];
                store_1d(Some(&mut *km), &format!("data_{irow}"), row)?;
            }
            ret.put_0a("data", AnyObject::KeyMap(km), None)?;
        }
        1 => store_1d(Some(&mut *ret), "data", first(vals, dim(0)?)?)?,
        0 => store_0d(Some(&mut *ret), "data", first(vals, 1)?[0])?,
        _ => {
            return Err(AstError::new(
                ErrorCode::Inter,
                format!(
                    "astWrite(YamlChan): Can only write 1 or 2 dimensional ASDF ndarrays \
                     (supplied 'ndim' is {ndim})."
                ),
            ));
        }
    }
    Ok(ret)
}

/// An ASDF `quantity` holding `vals` in `units`: a number for `ndim` 0, else
/// an [ndarray](write_asdf_ndarray) of `ndim` dimensions `dims`.
// C: WriteAsdfQuantity (:16953).
pub(super) fn write_asdf_quantity(
    ndim: i32,
    dims: &[usize],
    vals: &[f64],
    units: &str,
) -> AstResult<Option<Tree>> {
    let mut ret = Some(start_asdf_keymap(Some(tags::QUANTITY), false)?);
    if ndim == 0 {
        store_0d(ret.as_deref_mut(), "value", first(vals, 1)?[0])?;
    } else {
        let km = write_asdf_ndarray(ndim, dims, vals)?;
        ret = store_keymap(ret, "value", Some(km))?;
    }
    store_0c(ret.as_deref_mut(), "unit", false, units, None)?;
    Ok(ret)
}

/// Store the geocentric coordinates `obsgeo`, in metres, as the quantities
/// `x`, `y` and `z` of `ret`.
fn store_geocentric(ret: Option<Tree>, obsgeo: &[f64; 3]) -> AstResult<Option<Tree>> {
    let mut ret = ret;
    for (key, value) in ["x", "y", "z"].into_iter().zip(obsgeo) {
        let km = write_asdf_quantity(0, &[], std::slice::from_ref(value), "m")?;
        ret = store_keymap(ret, key, km)?;
    }
    Ok(ret)
}

/// An astropy `earthlocation` at the geocentric coordinates `obsgeo`, in
/// metres, on the WGS84 ellipsoid.
// C: WriteAsdfEarthLocation (:16270).
pub(super) fn write_asdf_earth_location(obsgeo: &[f64; 3]) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_keymap(Some(tags::EARTH_LOCATION), false)?;
    store_0c(Some(&mut *ret), "ellipsoid", false, "WGS84", None)?;
    store_geocentric(Some(ret), obsgeo)
}

/// An ASDF `time` of the TDB MJD `time`, with the observer's geocentric
/// coordinates `obsgeo`, in metres, unless one of them is
/// [`BAD_VALUE`].
// C: WriteAsdfTime (:17421).
pub(super) fn write_asdf_time(time: f64, obsgeo: &[f64; 3]) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_keymap(Some(tags::TIME), false)?;
    store_0d(Some(&mut *ret), "value", time)?;
    store_0c(Some(&mut *ret), "format", false, "mjd", None)?;
    store_0c(Some(&mut *ret), "scale", false, "tdb", None)?;
    if obsgeo.iter().all(|&v| v != BAD_VALUE) {
        store_geocentric(Some(ret), obsgeo)
    } else {
        Ok(Some(ret))
    }
}

/// An ASDF `affine` transform of `nin` inputs, with the `nin` by `nin`
/// matrix `mat`, row by row, and the translation `trans`, zero if none is
/// given.
// C: WriteAsdfAffine (:15643).
pub(super) fn write_asdf_affine(
    w: &mut Writer,
    nin: usize,
    mat: &[f64],
    trans: Option<&[f64]>,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, Some(tags::AFFINE), name, mapinv)?;
    let km = write_asdf_ndarray(2, &[nin, nin], mat)?;
    ret = store_keymap(ret, "matrix", Some(km))?;
    let zeros;
    let trans = match trans {
        Some(trans) => trans,
        None => {
            zeros = vec![0.0; nin];
            &zeros
        }
    };
    let km = write_asdf_ndarray(1, &[nin], trans)?;
    store_keymap(ret, "translation", Some(km))
}

/// An ASDF `compose` applying `map1` and then `map2`, or `None` if either
/// cannot be written.
// C: WriteAsdfCompose (:15970).
pub(super) fn write_asdf_compose(
    w: &mut Writer,
    map1: Part<'_>,
    map2: Part<'_>,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let km0 = part_keymap(w, map1, None)?;
    let km1 = part_keymap(w, map2, None)?;
    finish_pair(w, tags::COMPOSE, km0, km1, mapinv, name)
}

/// An ASDF `concatenate` applying `map1` to the first inputs and `map2` to
/// the rest, or `None` if either cannot be written.
///
/// A concatenate named as a scaling between radians and degrees passes its
/// name to the transforms of the Mappings it is given.
// C: WriteAsdfConcatenate (:16077).
pub(super) fn write_asdf_concatenate(
    w: &mut Writer,
    map1: Part<'_>,
    map2: Part<'_>,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let cname = name.filter(|n| R2D_NAMES.contains(n));
    let km0 = part_keymap(w, map1, cname)?;
    let km1 = part_keymap(w, map2, cname)?;
    finish_pair(w, tags::CONCATENATE, km0, km1, mapinv, name)
}

/// An ASDF `constant` transform of `nin` inputs whose output is `con`.
// C: WriteAsdfConstant (:16199).
pub(super) fn write_asdf_constant(
    w: &mut Writer,
    nin: i32,
    con: f64,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, Some(tags::CONSTANT), name, mapinv)?;
    store_0d(ret.as_deref_mut(), "value", con)?;
    store_0i(ret.as_deref_mut(), "dimensions", nin)?;
    Ok(ret)
}

/// An ASDF `identity` transform of `ndim` axes.
// C: WriteAsdfIdentity (:16471).
pub(super) fn write_asdf_identity(
    w: &mut Writer,
    ndim: i32,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, Some(tags::IDENTITY), name, mapinv)?;
    store_0i(ret.as_deref_mut(), "n_dims", ndim)?;
    Ok(ret)
}

/// An ASDF `polynomial` of `nin` inputs giving the output `iout` (0-based) of
/// the polynomials `coeffs`, or a Chebyshev `ortho_polynomial` with the
/// input domain `cheby` (lower and upper bounds) if one is given; `None` if
/// the output has no terms and there are two inputs or more.
///
/// The coefficients are written as an array of every power of the inputs up
/// to the highest used, with zero for each power not used: one row per power
/// of the first input, or a list for one input.
/// The array has at least two columns, or a list at least two elements, so
/// that a row is not written as a scalar.
// C: WriteAsdfPolynomial (:16641). Its `nout` argument is not used, and its
// `ncoeff` and `coeffs` are the terms `coeffs`; `ischeby`, `lbnd` and `ubnd`
// are `cheby`. C's array of coefficients is made with `astCalloc`, which
// gives NULL, and no error, for no elements; C then writes nothing.
pub(super) fn write_asdf_polynomial(
    w: &mut Writer,
    nin: usize,
    iout: usize,
    coeffs: &[PolyTerm],
    cheby: Option<(&[f64], &[f64])>,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let power = |term: &PolyTerm, i: usize| {
        term.powers
            .get(i)
            .copied()
            .ok_or_else(|| internal("a polynomial term has too few powers"))
    };
    let terms = || coeffs.iter().filter(|t| t.out_axis == iout + 1);

    // The number of powers of each input up to the highest used, 0 if there
    // is no term; C's `mxpow` plus one. A power too large for the table is
    // refused before any size is computed from it.
    let mut npow = [0usize, 0];
    for term in terms() {
        for (i, n) in npow.iter_mut().enumerate().take(nin.min(2)) {
            let p = power(term, i)?;
            if p >= MAX_YAML_WRITE_POLYNOMIAL_VALUES {
                return Err(polynomial_size_error());
            }
            *n = (*n).max(p + 1);
        }
    }
    if nin > 1 && npow[1] < 2 {
        npow[1] = 2;
    }
    if nin == 1 && npow[0] < 2 {
        npow[0] = 2;
    }
    let nrow = npow[0];
    let ncol = if nin > 1 { npow[1] } else { 1 };
    let size = nrow
        .checked_mul(ncol)
        .filter(|&n| n <= MAX_YAML_WRITE_POLYNOMIAL_VALUES)
        .ok_or_else(polynomial_size_error)?;
    if size == 0 {
        return Ok(None);
    }
    let mut cofs = vec![0.0; size];
    for term in terms() {
        // Each power is below its count, so the index is below `size`.
        let mut pc = power(term, 0)? * ncol;
        if nin > 1 {
            pc += power(term, 1)?;
        }
        cofs[pc] = term.coeff;
    }

    let mut ret = match cheby {
        Some(_) => {
            let mut ret = start_asdf_transform(w, Some(tags::ORTHO_POLYNOMIAL), name, mapinv)?;
            store_0c(
                ret.as_deref_mut(),
                "polynomial_type",
                false,
                "chebyshev",
                None,
            )?;
            ret
        }
        None => start_asdf_transform(w, Some(tags::POLYNOMIAL), name, mapinv)?,
    };
    let km = if nin > 1 {
        write_asdf_ndarray(2, &[ncol, nrow], &cofs)?
    } else {
        write_asdf_ndarray(1, &[nrow], &cofs)?
    };
    ret = store_keymap(ret, "coefficients", Some(km))?;

    if let Some((lbnd, ubnd)) = cheby {
        let bound = |b: &[f64], i: usize| {
            b.get(i)
                .copied()
                .ok_or_else(|| internal("a Chebyshev domain has too few bounds"))
        };
        let mut km = Box::new(KeyMap::new());
        km.set_sort_by(SortBy::AgeDown);
        km.put_0c(YAMLSEQ, "YES", None)?;
        km.put_1d("DOMAIN_1", &[bound(lbnd, 0)?, bound(ubnd, 0)?], None)?;
        if nin > 1 {
            km.put_1d("DOMAIN_2", &[bound(lbnd, 1)?, bound(ubnd, 1)?], None)?;
        }
        ret = store_keymap(ret, "domain", Some(km))?;
    }
    Ok(ret)
}

/// The error of a polynomial whose table of coefficients would hold more
/// than [`MAX_YAML_WRITE_POLYNOMIAL_VALUES`].
fn polynomial_size_error() -> AstError {
    AstError::new(
        ErrorCode::Yaml,
        format!(
            "astWrite(YamlChan): A polynomial whose table of coefficients would hold more \
             than {MAX_YAML_WRITE_POLYNOMIAL_VALUES} values cannot be written."
        ),
    )
}

/// An ASDF sky projection tagged `class`, if a tag is given, from pixels to
/// the sky if `pix2sky` is true, with the parameters `pv` in order.
// C: WriteAsdfProjection (:16863), whose parameters come in the order of the
// KeyMap holding them; `wcsmap_asdf_class` gives that order.
pub(super) fn write_asdf_projection(
    w: &mut Writer,
    class: Option<&str>,
    pix2sky: bool,
    pv: &[(&str, f64)],
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, class, name, mapinv)?;
    let direction = if pix2sky { "pix2sky" } else { "sky2pix" };
    store_0c(ret.as_deref_mut(), "direction", false, direction, None)?;
    for &(key, value) in pv {
        store_0d(ret.as_deref_mut(), key, value)?;
    }
    Ok(ret)
}

/// An ASDF `remap_axes` transform of `nin` inputs whose output `i` is the
/// input `mapping[i]`.
// C: WriteAsdfRemapAxes (:17027), whose `nout` is the length of `mapping`.
pub(super) fn write_asdf_remap_axes(
    w: &mut Writer,
    nin: i32,
    mapping: &[i32],
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, Some(tags::REMAP_AXES), name, mapinv)?;
    store_0i(ret.as_deref_mut(), "n_inputs", nin)?;
    store_1i(ret.as_deref_mut(), "mapping", mapping)?;
    Ok(ret)
}

/// An ASDF `rotate3d` transform by the Euler angles `angles` about the x,
/// z and x axes, in degrees.
// C: WriteAsdfRotate3d (:17103).
pub(super) fn write_asdf_rotate3d(
    w: &mut Writer,
    angles: [f64; 3],
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, Some(tags::ROTATE3D), name, mapinv)?;
    store_0d(ret.as_deref_mut(), "phi", angles[0])?;
    store_0d(ret.as_deref_mut(), "theta", angles[1])?;
    store_0d(ret.as_deref_mut(), "psi", angles[2])?;
    store_0c(ret.as_deref_mut(), "direction", false, "xzx", None)?;
    Ok(ret)
}

/// An ASDF `scale` transform by `factor`.
// C: WriteAsdfScale (:17176).
pub(super) fn write_asdf_scale(
    w: &mut Writer,
    factor: f64,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, Some(tags::SCALE), name, mapinv)?;
    store_0d(ret.as_deref_mut(), "factor", factor)?;
    Ok(ret)
}

/// An ASDF `shift` transform by `offset`.
// C: WriteAsdfShift (:17241).
pub(super) fn write_asdf_shift(
    w: &mut Writer,
    offset: f64,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, Some(tags::SHIFT), name, mapinv)?;
    store_0d(ret.as_deref_mut(), "offset", offset)?;
    Ok(ret)
}

/// A GWCS `spherical_cartesian` transform, from spherical to Cartesian
/// coordinates if `spherical_to_cartesian` is true, else the reverse.
// C: WriteAsdfSphericalCartesian (:20869).
pub(super) fn write_asdf_spherical_cartesian(
    w: &mut Writer,
    spherical_to_cartesian: bool,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, Some(tags::SPHERICAL_CARTESIAN), name, mapinv)?;
    let kind = if spherical_to_cartesian {
        "spherical_to_cartesian"
    } else {
        "cartesian_to_spherical"
    };
    store_0c(ret.as_deref_mut(), "transform_type", false, kind, None)?;
    Ok(ret)
}

/// An ASDF `divide` transform, whose output is the output of `mapa` divided
/// by that of `mapb`.
///
/// Each Mapping is written with no inverse of its own, unless something
/// else is already known about it.
/// The `divide` is `None` if either Mapping, or the custom inverse, cannot be
/// written.
// C: WriteAsdfDivide (:20760), which writes the two Mappings before it
// starts the divide, and so writes the custom inverse only if both were
// written.
pub(super) fn write_asdf_divide(
    w: &mut Writer,
    mapa: MapRef<'_>,
    mapb: MapRef<'_>,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    fn without_inverse(map: MapRef<'_>) -> MapRef<'_> {
        match map.proxy {
            Proxy::Unset => MapRef {
                proxy: Proxy::NoInv,
                ..map
            },
            _ => map,
        }
    }
    let kma = w.write_mapping(without_inverse(mapa), None, None)?;
    let kmb = w.write_mapping(without_inverse(mapb), None, None)?;
    let (Some(kma), Some(kmb)) = (kma, kmb) else {
        return Ok(None);
    };
    let Some(mut ret) = start_asdf_transform(w, Some(tags::DIVIDE), name, mapinv)? else {
        return Ok(None);
    };
    store_forward(&mut ret, kma, kmb)?;
    Ok(Some(ret))
}

/// A GWCS `fitswcs_imaging` transform with the reference pixel `crpix`, the
/// reference sky position `crval`, the increments `cdelt`, the rotation
/// matrix `pc` (row by row) and the projection of `wcsmap`.
// C: WriteAsdfFitswcsImaging (:20653). A projection ASDF has no class for is
// written with no tag, as C writes it; the readers that make the WcsMap of
// a `fitswcs_imaging` make none such.
#[allow(clippy::too_many_arguments)]
pub(super) fn write_asdf_fitswcs_imaging(
    w: &mut Writer,
    crpix: &[f64; 2],
    crval: &[f64; 2],
    cdelt: &[f64; 2],
    pc: &[f64; 4],
    wcsmap: &WcsMap,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let mut ret = start_asdf_transform(w, Some(tags::FITSWCS_IMAGING), name, mapinv)?;
    for (key, vals) in [("crpix", crpix), ("crval", crval), ("cdelt", cdelt)] {
        let km = write_asdf_ndarray(1, &[2], vals)?;
        ret = store_keymap(ret, key, Some(km))?;
    }
    let km = write_asdf_ndarray(2, &[2, 2], pc)?;
    ret = store_keymap(ret, "pc", Some(km))?;
    let (class, pv) = wcsmap_asdf_params(wcsmap)?.unzip();
    let pv = pv.unwrap_or_default();
    let km = write_asdf_projection(w, class, wcsmap.is_inverted(), &pv, None, None)?;
    store_keymap(ret, "projection", km)
}

/// The tag of the ASDF projection of `proj`, and its parameters, each with
/// the index `m` of the parameter `PVi_m` of the latitude axis that gives
/// it, in the order they are written; `None` for a projection ASDF does not
/// have.
// C: WcsMapAsdfClass (:19053). C stores the parameters in a KeyMap with no
// SortBy and writes them in the order of its hash table: by bucket, the djb2
// hash of the key modulo 16, and within a bucket the last stored first. The
// order below is that order, which `wcsmap_parameters_are_in_cs_hash_order`
// derives from the order C stores them in.
pub(super) fn wcsmap_asdf_class(
    proj: WcsProjection,
) -> Option<(&'static str, &'static [(&'static str, usize)])> {
    use WcsProjection as P;
    let class: (&str, &[(&str, usize)]) = match proj {
        P::Tan => ("asdf/transform/gnomonic-1.2.0", &[]),
        P::Air => ("asdf/transform/airy-1.2.0", &[("theta_b", 1)]),
        P::Sin => (
            "asdf/transform/slant_orthographic-1.2.0",
            &[("xi", 1), ("eta", 2)],
        ),
        P::Szp => (
            "asdf/transform/slant_zenithal_perspective-1.2.0",
            &[("phi0", 2), ("mu", 1), ("theta0", 3)],
        ),
        P::Stg => ("asdf/transform/stereographic-1.2.0", &[]),
        P::Zea => ("asdf/transform/zenithal_equal_area-1.2.0", &[]),
        P::Arc => ("asdf/transform/zenithal_equidistant-1.2.0", &[]),
        P::Azp => (
            "asdf/transform/zenithal_perspective-1.3.0",
            &[("mu", 1), ("gamma", 2)],
        ),
        P::Hpx => ("asdf/transform/healpix-1.2.0", &[("X", 2), ("H", 1)]),
        P::Xph => ("asdf/transform/healpix_polar-1.2.0", &[]),
        P::Coe => (
            "asdf/transform/conic_equal_area-1.3.0",
            &[("sigma", 1), ("delta", 2)],
        ),
        P::Cod => (
            "asdf/transform/conic_equidistant-1.3.0",
            &[("sigma", 1), ("delta", 2)],
        ),
        P::Coo => (
            "asdf/transform/conic_orthomorphic-1.3.0",
            &[("sigma", 1), ("delta", 2)],
        ),
        P::Cop => (
            "asdf/transform/conic_perspective-1.3.0",
            &[("sigma", 1), ("delta", 2)],
        ),
        P::Cea => (
            "asdf/transform/cylindrical_equal_area-1.3.0",
            &[("lambda", 1)],
        ),
        P::Cyp => (
            "asdf/transform/cylindrical_perspective-1.3.0",
            &[("lambda", 2), ("mu", 1)],
        ),
        P::Mer => ("asdf/transform/mercator-1.2.0", &[]),
        P::Car => ("asdf/transform/plate_carree-1.2.0", &[]),
        P::Bon => ("asdf/transform/bonne_equal_area-1.3.0", &[("theta1", 1)]),
        P::Pco => ("asdf/transform/polyconic-1.2.0", &[]),
        P::Ait => ("asdf/transform/hammer_aitoff-1.2.0", &[]),
        P::Mol => ("asdf/transform/molleweide-1.2.0", &[]),
        P::Par => ("asdf/transform/parabolic-1.2.0", &[]),
        P::Sfl => ("asdf/transform/sanson_flamsteed-1.2.0", &[]),
        P::Csc => ("asdf/transform/cobe_quad_spherical_cube-1.2.0", &[]),
        P::Qsc => ("asdf/transform/quad_spherical_cube-1.2.0", &[]),
        P::Tsc => ("asdf/transform/tangential_spherical_cube-1.2.0", &[]),
        _ => return None,
    };
    Some(class)
}

/// A parameter of an ASDF projection: its key and value.
pub(super) type ProjectionParameter = (&'static str, f64);

/// The tag of the ASDF projection of `map`, and the values of its
/// parameters, from the latitude axis of `map`, in the order they are
/// written; `None` for a projection ASDF does not have.
// C: WcsMapAsdfClass (:19053), with `astGetPV( map, ilat, m )`.
pub(super) fn wcsmap_asdf_params(
    map: &WcsMap,
) -> AstResult<Option<(&'static str, Vec<ProjectionParameter>)>> {
    let Some((class, keys)) = wcsmap_asdf_class(map.projection()) else {
        return Ok(None);
    };
    let pv = keys
        .iter()
        .map(|&(key, m)| Ok((key, map.get_pv(map.latax(), m)?)))
        .collect::<AstResult<Vec<_>>>()?;
    Ok(Some((class, pv)))
}

#[cfg(test)]
mod tests;
