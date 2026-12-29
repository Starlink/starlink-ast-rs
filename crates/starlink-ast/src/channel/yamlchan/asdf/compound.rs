// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The ASDF transforms that hold other transforms, and the polynomials.
//!
//! A `compose` applies its transforms in series and a `concatenate` in
//! parallel, each becoming a CmpMap; a `fix_inputs` feeds constants to some
//! inputs of its transform through a PermMap.
//! A `polynomial` becomes a PolyMap and an `ortho_polynomial` a ChebyMap,
//! either preceded by a WinMap where the transform maps a domain onto a
//! window.
//! A `compose` of a PermMap that copies its inputs to several polynomials of
//! one output applied in parallel, the form in which a polynomial of several
//! outputs is written, is read back as that one PolyMap or ChebyMap.

// C: yamlchan.c `ReadCompose` (:8192), `ReadConcatenate` (:8298),
// `ReadFixInputs` (:8806), `ReadPoly` (:9764), `ReadPolynomial` (:10096),
// `ReadOrthoPolynomial` (:9619) and the helper `IsPolyMap` (:6748). The
// fold of an explicit inverse into its transform is in `ReadTransform`,
// ported in `mod.rs`.
//
// The recursive readers keep their frames small as `mod.rs` describes.

use crate::error::{AstResult, ErrorCode};
use crate::keymap::KeyMap;
use crate::mappings::simplify::flatten;
use crate::mappings::{
    ChebyMap, CmpMap, Composition, DynMapping, Mapping, PermMap, PolyMap, PolyTerm,
    SimplifyOutcome, UnitMap, WinMap,
};

use super::class::{error_naming_class, get0_a, get0_c, get1_a, get1_d, get1_i, is_a};
use super::simple::{in_context, required, series};
use super::values::{NdArray, get_quantity_v, get_sequence, read_ndarray};
use super::{
    AsdfReader, MXDIM, Nested, Size, c_dim, c_int, check_ncoord, expect_class, read_error,
    read_transform,
};

/// The most coefficients a row of a polynomial's coefficients may hold, and
/// the most rows, when they are given as a sequence of sequences.
// C: MXORD.
const MXORD: usize = 100;

/// The transforms of the `forward` property of `km`, at least one of them.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if `forward` is absent, which it is when it is an
/// empty sequence, since the document's reader stores none, and the
/// KeyMap's error if it holds something other than transforms.
// C: the reading of `forward` in ReadCompose and ReadConcatenate, which
// stop when Get1A fails.
fn forward_transforms(km: &KeyMap) -> AstResult<Vec<&KeyMap>> {
    let nmap = if km.map_has_key("forward")? {
        km.map_length("forward")?
    } else {
        0
    };
    let maps = get1_a(km, "forward", false, c_int(nmap))?.unwrap_or_default();
    if maps.is_empty() {
        return Err(read_error(
            ErrorCode::Inter,
            "A 'forward' property holds no transforms (internal AST programming error).",
        ));
    }
    Ok(maps)
}

/// The Mapping the ASDF `compose` transform `km` describes: its transforms
/// applied in series, or the one PolyMap or ChebyMap they are equivalent to.
// C: ReadCompose (:8192).
pub(super) fn read_compose(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    in_context("compose", read_compose_inner(r, km))
}

fn read_compose_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    let maps = tri!(compound_transforms(km, "compose"));
    // `forward_transforms` refuses an empty list, so `maps[0]` exists.
    let mut result = tri!(read_transform(r, maps[0]));
    for sub in &maps[1..] {
        let next = tri!(read_transform(r, sub));
        result = tri!(in_series(result, next));
    }
    is_poly_map(result)
}

/// The transforms of the `forward` property of the ASDF `compose` or
/// `concatenate` (`class`) transform `km`.
#[inline(never)]
fn compound_transforms<'k>(km: &'k KeyMap, class: &str) -> AstResult<Vec<&'k KeyMap>> {
    expect_class(km, class, |got| {
        format!("Expected KeyMap to hold an ASDF {class} but got a {got}")
    })?;
    forward_transforms(km)
}

/// `first` followed by `second`.
#[inline(never)]
fn in_series(first: Nested, second: Nested) -> AstResult<Nested> {
    let size = Size::wrap(first.size, second.size)?;
    Ok(Nested {
        map: Box::new(series(first.map, second.map)?),
        size,
    })
}

/// `first` beside `second`.
#[inline(never)]
fn in_parallel(first: Nested, second: Nested) -> AstResult<Nested> {
    let size = Size::wrap(first.size, second.size)?;
    Ok(Nested {
        map: Box::new(CmpMap::new(first.map, second.map, Composition::Parallel)?),
        size,
    })
}

/// The Mapping the ASDF `concatenate` transform `km` describes: its
/// transforms applied in parallel, simplified if that gives a single
/// Mapping that is not a CmpMap.
// C: ReadConcatenate (:8298).
pub(super) fn read_concatenate(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    in_context("concatenate", read_concatenate_inner(r, km))
}

fn read_concatenate_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    let maps = tri!(compound_transforms(km, "concatenate"));
    // `forward_transforms` refuses an empty list, so `maps[0]` exists.
    let mut result = tri!(read_transform(r, maps[0]));
    for sub in &maps[1..] {
        let next = tri!(read_transform(r, sub));
        result = tri!(in_parallel(result, next));
    }
    simplified_concatenate(r, km, result)
}

/// The Mapping a `concatenate` gives for its transforms applied in parallel,
/// `result`: `result`, or its simplification if that is a single Mapping that
/// is not a CmpMap.
#[inline(never)]
fn simplified_concatenate(r: &mut AsdfReader, km: &KeyMap, result: Nested) -> AstResult<Nested> {
    r.simplifying(km, result.map.as_ref())?;
    let (smap, map) = simplify_keeping(result.map)?;
    if smap.as_any().is::<CmpMap>() {
        // The Mapping as built, whose size is known.
        Ok(Nested {
            map,
            size: result.size,
        })
    } else {
        Nested::simplified(smap)
    }
}

// C: `astSimplify( map )` by a caller that keeps `map`.
/// Simplify `map` for a caller that keeps it: the simplified Mapping, and
/// `map` as the caller then holds it.
///
/// When nothing reduces, the record that `map` has been simplified is on
/// `map`; when something reduces, the records the reduction wrote on `map`'s
/// components stay on them.
fn simplify_keeping(map: DynMapping) -> AstResult<(DynMapping, DynMapping)> {
    let (simplified, outcome) = map.simplify_with_outcome()?;
    match outcome {
        SimplifyOutcome::Changed(records) => {
            let mut map = map;
            if let Some(records) = records {
                records.apply_to(map.as_mut());
            }
            Ok((simplified, map))
        }
        SimplifyOutcome::Unchanged | SimplifyOutcome::Failed => {
            Ok((simplified.clone_box(), simplified))
        }
    }
}

/// The values of a PermMap's forward (`out`) or inverse permutation as C's
/// accessors give them, in the encoding of [`PermMap::new`]: the stored
/// array, or for the null permutation each coordinate copying the one of the
/// same number, holding as many values as the PermMap as it stands has
/// outputs (`out`) or inputs.
///
/// # Errors
///
/// [`ErrorCode::Inter`] if the stored array is shorter than that.
// C: astGetOutPerm and astGetInPerm (permmap.c:596, :519), which copy the
// array the PermMap was made with but size the copy by its Nout or Nin,
// which an inverted PermMap swaps. The callers ask for the forward
// permutation of a PermMap a reader made, which no reader inverts, so the
// copy is never longer than the array; were it, C would read past the end.
pub(super) fn c_perm(pm: &PermMap, out: bool) -> AstResult<Vec<i64>> {
    let (n, stored) = if out {
        (pm.nout(), pm.stored_outperm())
    } else {
        (pm.nin(), pm.stored_inperm())
    };
    match stored {
        None => Ok((1..=n as i64).collect()),
        Some(stored) => match stored.get(..n) {
            Some(perm) => Ok(perm.to_vec()),
            None => Err(read_error(
                ErrorCode::Inter,
                "A PermMap holds fewer permutation values than it has coordinates (internal \
                 AST programming error).",
            )),
        },
    }
}

/// A PolyMap or ChebyMap.
pub(super) enum Poly<'a> {
    Plain(&'a PolyMap),
    Cheby(&'a ChebyMap),
}

impl<'a> Poly<'a> {
    /// `map` as a PolyMap or ChebyMap, the classes C's PolyMap test accepts.
    pub(super) fn of(map: &'a dyn Mapping) -> Option<Self> {
        let any = map.as_any();
        if let Some(pm) = any.downcast_ref::<PolyMap>() {
            Some(Poly::Plain(pm))
        } else {
            any.downcast_ref::<ChebyMap>().map(Poly::Cheby)
        }
    }

    pub(super) fn is_cheby(&self) -> bool {
        matches!(self, Poly::Cheby(_))
    }

    /// The polynomial's coefficients in the direction `forward`.
    // C: astPolyCoeffs.
    pub(super) fn coeffs(&self, forward: bool) -> Vec<PolyTerm> {
        match self {
            Poly::Plain(pm) => pm.coeffs(forward),
            Poly::Cheby(cm) => cm.coeffs(forward),
        }
    }
}

/// `map`, or the PolyMap or ChebyMap it is equivalent to if it is a series
/// CmpMap of a PermMap that copies its inputs to each of several polynomials
/// of one output, of the same class, applied in parallel.
// C: IsPolyMap (:6748).
#[inline(never)]
fn is_poly_map(map: Nested) -> AstResult<Nested> {
    let Some(cmp) = map.map.as_any().downcast_ref::<CmpMap>() else {
        return Ok(map);
    };
    // C clears the CmpMap's Invert to look at its components as made.
    if cmp.composition() != Composition::Series {
        return Ok(map);
    }
    let (map1, invert1, map2, invert2) = (cmp.first(), cmp.inv_a(), cmp.second(), cmp.inv_b());
    let Some(perm) = map1.as_any().downcast_ref::<PermMap>() else {
        return Ok(map);
    };
    if !map2.as_any().is::<CmpMap>() {
        return Ok(map);
    }
    let (outperm, nin_perm, nout_perm) = if invert1 == perm.is_inverted() {
        (c_perm(perm, true)?, perm.nin(), perm.nout())
    } else {
        (c_perm(perm, false)?, perm.nout(), perm.nin())
    };

    // The components of the parallel CmpMap, each as it is applied. C's
    // astMapList takes the Invert value to give the CmpMap, `flatten` a flip
    // of the value it has.
    let mut list = Vec::new();
    for (mut m, effective, _) in flatten(map2, invert2 != map2.is_inverted(), false)? {
        if effective {
            m.invert();
        }
        list.push(m);
    }
    let nmap = list.len();
    if nmap <= 1 || Some(nout_perm) != nin_perm.checked_mul(nmap) {
        return Ok(map);
    }

    let mut ok = true;
    let mut ischeby = false;
    let mut lbnd: Vec<f64> = Vec::new();
    let mut ubnd: Vec<f64> = Vec::new();
    for (i, m) in list.iter().enumerate() {
        if !ok {
            break;
        }
        let poly = Poly::of(m.as_ref());
        ok = poly.is_some() && m.nout() == 1 && m.nin() == nin_perm;
        let this_cheby = poly.as_ref().is_some_and(Poly::is_cheby);
        if i == 0 {
            ischeby = this_cheby;
        } else if ischeby != this_cheby {
            ok = false;
        }
        if ok && let Some(Poly::Cheby(cm)) = poly {
            // The domains should agree; take their intersection.
            let (this_lbnd, this_ubnd) = cm.domain(true);
            if i == 0 {
                (lbnd, ubnd) = (this_lbnd, this_ubnd);
            } else {
                // Each ChebyMap here has `nin_perm` inputs (`ok` checked it),
                // so each domain, the first included, has `nin_perm` bounds.
                for j in 0..nin_perm {
                    if this_lbnd[j] > lbnd[j] {
                        lbnd[j] = this_lbnd[j];
                    }
                    if this_ubnd[j] < ubnd[j] {
                        ubnd[j] = this_ubnd[j];
                    }
                }
            }
        }
    }

    // The PermMap must give each polynomial a copy of its inputs.
    if ok {
        ok = (0..nmap)
            .all(|i| (0..nin_perm).all(|j| outperm.get(i * nin_perm + j) == Some(&(j as i64 + 1))));
    }
    if !ok {
        return Ok(map);
    }

    let mut terms = Vec::new();
    for (i, m) in list.iter().enumerate() {
        if let Some(poly) = Poly::of(m.as_ref()) {
            for mut term in poly.coeffs(true) {
                term.out_axis = i + 1;
                terms.push(term);
            }
        }
    }
    let poly: DynMapping = if ischeby {
        Box::new(ChebyMap::new(
            nin_perm, nmap, &terms, None, &lbnd, &ubnd, None, None,
        )?)
    } else {
        Box::new(PolyMap::new(nin_perm, nmap, &terms, None)?)
    };
    Nested::leaf(poly)
}

/// The Mapping the ASDF `fix_inputs` transform `km` describes: its
/// transform, with the inputs its `keys` name fixed at its `values` by a
/// PermMap in front of it.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if `km` is not a fix_inputs, if `forward` does not
///   hold the transform and the keys and values, if the keys and values
///   differ in number, or if a key repeats another or names no input of the
///   transform.
/// - [`ErrorCode::Yaml`] if the Mapping would nest Mappings deeper than
///   [`MAX_YAML_MAPPING_NESTING`](crate::constants::MAX_YAML_MAPPING_NESTING) or
///   combine more than [`MAX_YAML_MAPPINGS`](crate::constants::MAX_YAML_MAPPINGS).
// C: ReadFixInputs (:8806).
pub(super) fn read_fix_inputs(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    in_context("fix_inputs", read_fix_inputs_inner(r, km))
}

fn read_fix_inputs_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    let (transform, fixed) = tri!(fix_inputs_forward(km));
    let map = tri!(read_transform(r, transform));
    fix_inputs(km, fixed, map)
}

/// The transform of the ASDF `fix_inputs` transform `km`, and the mapping
/// holding its keys and values.
#[inline(never)]
fn fix_inputs_forward(km: &KeyMap) -> AstResult<(&KeyMap, &KeyMap)> {
    expect_class(km, "fix_inputs", |class| {
        format!("Expected KeyMap to hold an ASDF fix_inputs but got a {class}")
    })?;
    let subkm = get1_a(km, "forward", false, -2)?.unwrap_or_default();
    let (Some(&transform), Some(&fixed)) = (subkm.first(), subkm.get(1)) else {
        return Err(read_error(
            ErrorCode::Inter,
            "A fix_inputs 'forward' has the wrong length (internal AST programming error).",
        ));
    };
    Ok((transform, fixed))
}

/// The Mapping `map`, read from the transform of the ASDF `fix_inputs`
/// transform `km`, with the inputs the keys of `fixed` name fixed at its
/// values.
#[inline(never)]
fn fix_inputs(km: &KeyMap, fixed: &KeyMap, map: Nested) -> AstResult<Nested> {
    // The keys may be strings in ASDF; only integers are read.
    let keys = get1_i(fixed, "keys", false, MXDIM as i32)?.unwrap_or_default();
    let values = get1_d(fixed, "values", false, MXDIM as i32)?.unwrap_or_default();
    if keys.len() != values.len() {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "Different numbers of keys and values ({} and {}) found.",
                keys.len(),
                values.len()
            ),
        ));
    }
    if keys.is_empty() {
        return Ok(map);
    }

    // Each key must name a different input of the transform; the keys are
    // checked in turn, each first for its range and then against the keys
    // before it.
    let nout = map.map.nin();
    for (ikey, &key) in keys.iter().enumerate() {
        if usize::try_from(key).map_or(true, |k| k >= nout) {
            return Err(error_naming_class(km, ErrorCode::Byaml, |class| {
                format!(
                    "Property 'keys' in a '{class}' holds {key}, which is not the index of one \
                     of the {} inputs of the transform.",
                    c_int(nout)
                )
            }));
        }
        if keys[..ikey].contains(&key) {
            return Err(error_naming_class(km, ErrorCode::Byaml, |class| {
                format!("Property 'keys' in a '{class}' holds {key} more than once.")
            }));
        }
    }

    // The PermMap's outputs are the transform's inputs; each fixed one takes
    // its value, and the others take the PermMap's inputs in order.
    const UNSET: i64 = i64::MIN;
    let mut outperm = vec![UNSET; nout];
    // Each key was checked above to be in 0..nout and to differ from the
    // others, so it indexes `outperm`, and there are no more keys than
    // `nout`; `ikey` is below MXDIM.
    for (ikey, &key) in keys.iter().enumerate() {
        outperm[key as usize] = -(ikey as i64 + 1);
    }
    let mut inperm = Vec::with_capacity(nout - keys.len());
    for (iout, out) in outperm.iter_mut().enumerate() {
        if *out == UNSET {
            inperm.push(iout as i64 + 1);
            *out = inperm.len() as i64;
        }
    }
    check_ncoord("PermMap", inperm.len() as i64, nout as i64)?;
    // C allocates the inverse array by its length, so for no inputs it has
    // none, the null permutation.
    let pmap = PermMap::with_null_perms(
        inperm.len(),
        (!inperm.is_empty()).then_some(inperm.as_slice()),
        nout,
        Some(&outperm),
        &values,
    )?;
    let size = Size::wrap(Size::ONE, map.size)?;
    Ok(Nested {
        map: Box::new(series(Box::new(pmap), map.map)?),
        size,
    })
}

/// The Mapping the ASDF `polynomial` transform `km` describes.
// C: ReadPolynomial (:10096).
pub(super) fn read_polynomial(r: &mut AsdfReader, km: &KeyMap) -> AstResult<DynMapping> {
    in_context("polynomial", read_polynomial_inner(r, km))
}

fn read_polynomial_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "polynomial", |class| {
        format!("Expected KeyMap to hold an ASDF polynomial but got a {class}")
    })?;
    read_poly(r, km, false)
}

/// The Mapping the ASDF `ortho_polynomial` transform `km` describes.
// C: ReadOrthoPolynomial (:9619).
pub(super) fn read_ortho_polynomial(r: &mut AsdfReader, km: &KeyMap) -> AstResult<DynMapping> {
    in_context("ortho_polynomial", read_ortho_polynomial_inner(r, km))
}

fn read_ortho_polynomial_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "ortho_polynomial", |class| {
        format!("Expected KeyMap to hold an ASDF ortho_polynomial but got a {class}")
    })?;
    read_poly(r, km, true)
}

/// The coefficients of a polynomial given as a sequence of sequences in
/// `subkm`, its rows held as `coefficients_<i>`: the values, row after row,
/// and the numbers of columns and rows.
fn read_coefficient_rows(subkm: &KeyMap) -> AstResult<(Vec<f64>, usize, usize)> {
    let mut cofs = Vec::new();
    let mut ncol0 = 0;
    let mut irow = 0;
    loop {
        let rowname = format!("coefficients_{irow}");
        irow += 1;
        // The rows go into an array of MXORD rows of MXORD values; past the
        // last row it holds, count the rows there are and report them.
        if irow > MXORD && subkm.map_has_key(&rowname)? {
            let mut nrow = irow;
            while subkm.map_has_key(&format!("coefficients_{nrow}"))? {
                nrow += 1;
            }
            return Err(read_error(
                ErrorCode::Byaml,
                &format!(
                    "The coefficients array has {} rows - no more than {MXORD} are allowed.",
                    c_int(nrow)
                ),
            ));
        }
        let Some(row) = get1_d(subkm, &rowname, true, MXORD as i32)? else {
            break;
        };
        let ncol = row.len();
        if irow == 1 {
            ncol0 = ncol;
        } else if ncol != ncol0 {
            return Err(read_error(
                ErrorCode::Byaml,
                &format!(
                    "The coefficients array has {} column(s) for row 1 but {} column(s) for \
                     row {irow}.",
                    c_int(ncol0),
                    c_int(ncol)
                ),
            ));
        }
        cofs.extend(row);
    }
    Ok((cofs, ncol0, irow - 1))
}

/// The bounds a domain or window gives the corners of the box it describes:
/// the lower bound and the upper bound of each of `ndim` axes.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] with the text `what` names if the array is not
/// `ndim` pairs of two values.
fn corners(array: &NdArray, what: &str, ndim: usize) -> AstResult<([f64; 2], [f64; 2])> {
    // One [lower,upper] pair per input, so a polynomial of one input may
    // have a flat pair or a list holding one pair.
    let npair = if array.dims.len() == 1 {
        1
    } else {
        array.dims.get(1).copied().unwrap_or(0)
    };
    let width = array.dims.first().copied().unwrap_or(0);
    if width != 2 || npair != ndim {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "The {what} array holds {} pair(s) of {} value(s) - should be {ndim} pair(s) of \
                 2.",
                c_dim(npair),
                c_dim(width)
            ),
        ));
    }
    let v = |i: usize| {
        array.values.get(i).copied().ok_or_else(|| {
            read_error(
                ErrorCode::Inter,
                "An array holds fewer values than its dimensions say (internal AST \
                 programming error).",
            )
        })
    };
    let mut lower = [-1.0; 2];
    let mut upper = [1.0; 2];
    lower[0] = v(0)?;
    upper[0] = v(1)?;
    if ndim == 2 {
        lower[1] = v(2)?;
        upper[1] = v(3)?;
    }
    Ok((lower, upper))
}

/// The Mapping an ASDF `polynomial` (`is_ortho` false) or `ortho_polynomial`
/// `km` describes: a PolyMap or ChebyMap of one output and one input per
/// axis of its coefficients, preceded by a WinMap where its `domain` and
/// `window` require one.
///
/// The coefficients may be a quantity, whose unit is ignored, an ndarray, or
/// a sequence of sequences.
/// Of a two-dimensional array, the row gives the power of the first input
/// and the column the power of the second; of a one-dimensional array, the
/// position gives the power of the only input.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if the coefficients are absent, are not an array of
/// one or two axes, or have rows of differing lengths, if the domain or
/// window is not one pair of values per input, or if an `ortho_polynomial`
/// has a `polynomial_type` other than `chebyshev`.
// C: ReadPoly (:9764).
//
// For an ortho_polynomial C builds the ChebyMap that has the domain only
// when the window is [-1,1] on each axis of the polynomial. Otherwise C
// gives the ChebyMap the box [-1,1] and maps onto it with a WinMap, which it
// builds from the corners it has just reset to [-1,1] rather than from the
// domain, so the domain is lost (docs/issues/c-library-quirks.md); the port
// does the same.
pub(super) fn read_poly(r: &mut AsdfReader, km: &KeyMap, is_ortho: bool) -> AstResult<DynMapping> {
    // The other bases an ortho_polynomial can have need other basis functions
    // than a ChebyMap's. One that names no basis is taken to be Chebyshev.
    if is_ortho {
        let basis = get0_c(km, "polynomial_type", true, Some("chebyshev"))?;
        if let Some(basis) = basis
            && !basis.eq_ignore_ascii_case("chebyshev")
        {
            return Err(read_error(
                ErrorCode::Byaml,
                &format!(
                    "The '{basis}' polynomial_type of an ASDF ortho_polynomial is not supported \
                     by AST (only 'chebyshev' is)."
                ),
            ));
        }
    }

    let subkm = required(get0_a(km, "coefficients", false, None)?)?;

    // The coefficients, the first axis varying fastest, and C's number of
    // dimensions and the lengths of the first two.
    let (values, ndim, dims) = if is_a(subkm, "quantity")? {
        let array = get_quantity_v(km, "coefficients", None, false, 2)?;
        array_parts(array)
    } else if is_a(subkm, "ndarray")? {
        array_parts(Some(read_ndarray(subkm, 2)?))
    } else {
        let (cofs, ncol0, nrow) = read_coefficient_rows(subkm)?;
        (cofs, 2, [ncol0, nrow])
    };
    if ndim != 1 && ndim != 2 {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!("The coefficients array has {ndim} dimensions (must be 1 or 2)."),
        ));
    }
    let (ncol, nrow) = if ndim == 1 {
        (dims[0], 1)
    } else {
        (dims[0], dims[1])
    };
    if ncol.checked_mul(nrow) != Some(values.len()) {
        return Err(read_error(
            ErrorCode::Inter,
            "The coefficients array holds a number of values its dimensions do not give \
             (internal AST programming error).",
        ));
    }

    // One term for each coefficient that is not zero.
    let mut terms = Vec::new();
    for (j, row) in values.chunks(ncol.max(1)).enumerate().take(nrow) {
        for (i, &coeff) in row.iter().enumerate() {
            if coeff != 0.0 {
                let powers = if ndim == 2 { vec![j, i] } else { vec![i] };
                terms.push(PolyTerm {
                    coeff,
                    powers,
                    out_axis: 1,
                });
            }
        }
    }

    let domain = get_sequence(km, "domain", true, 2)?;
    let window = get_sequence(km, "window", true, 2)?;

    let poly = |ina: &[f64], inb: &[f64]| -> AstResult<DynMapping> {
        if is_ortho {
            Ok(Box::new(ChebyMap::new(
                ndim, 1, &terms, None, ina, inb, None, None,
            )?))
        } else {
            Ok(Box::new(PolyMap::new(ndim, 1, &terms, None)?))
        }
    };
    // `ndim` is 1 or 2 (checked above), so `[..ndim]` of a two-axis box
    // is in range.
    let unit_box = ([-1.0; 2], [1.0; 2]);

    if domain.is_none() && window.is_none() {
        let (ina, inb) = unit_box;
        return poly(&ina[..ndim], &inb[..ndim]);
    }

    // C checks the window even after the domain has failed its check.
    let domain_corners = domain
        .as_ref()
        .map_or(Ok(unit_box), |d| corners(d, "domain", ndim));
    let window_corners = window
        .as_ref()
        .map_or(Ok(unit_box), |w| corners(w, "window", ndim));
    let ((ina, inb), (outa, outb)) = match (domain_corners, window_corners) {
        (Ok(d), Ok(w)) => (d, w),
        (Err(e), Ok(_)) | (Ok(_), Err(e)) => return Err(e),
        (Err(d), Err(w)) => {
            return Err(super::report_after(d, w.code(), w.message()));
        }
    };

    // Only the first axis of the window exists for a polynomial of one input.
    if is_ortho
        && outa[0] == -1.0
        && outb[0] == 1.0
        && (ndim == 1 || (outa[1] == -1.0 && outb[1] == 1.0))
    {
        return poly(&ina[..ndim], &inb[..ndim]);
    }

    let (ina, inb) = if is_ortho { unit_box } else { (ina, inb) };
    let pm = poly(&ina[..ndim], &inb[..ndim])?;
    let wm: DynMapping = Box::new(WinMap::from_corners(
        &ina[..ndim],
        &inb[..ndim],
        &outa[..ndim],
        &outb[..ndim],
    )?);
    r.simplifying(km, wm.as_ref())?;
    let (sm, wm) = simplify_keeping(wm)?;
    if sm.as_any().is::<UnitMap>() {
        Ok(pm)
    } else {
        Ok(Box::new(series(wm, pm)?))
    }
}

/// The values, C's number of dimensions and the lengths of the first two
/// axes of an array; no array has no dimensions.
fn array_parts(array: Option<NdArray>) -> (Vec<f64>, usize, [usize; 2]) {
    match array {
        Some(NdArray { values, dims }) => {
            let d0 = dims.first().copied().unwrap_or(0);
            let d1 = dims.get(1).copied().unwrap_or(0);
            (values, dims.len(), [d0, d1])
        }
        None => (Vec::new(), 0, [0, 0]),
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{sub, tree};
    use super::*;

    fn read(text: &str) -> AstResult<DynMapping> {
        let km = tree(text);
        let mut r = AsdfReader::new(false);
        read_transform(&mut r, sub(&km, "t")).map(|n| n.map)
    }

    fn refused(text: &str, message: &str) {
        let err = read(text).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(err.message(), format!("astRead(YamlChan): {message}"));
    }

    #[test]
    fn a_compose_of_no_transforms_is_refused() {
        for doc in [
            "t: !s!asdf/transform/compose-1.2.0 {forward: []}",
            "t: !s!asdf/transform/compose-1.2.0 {name: c}",
        ] {
            refused(
                doc,
                "Failed to find property 'forward' in a 'asdf/transform/compose-1.2.0'.",
            );
        }
    }

    #[test]
    fn a_concatenate_of_no_transforms_is_refused() {
        refused(
            "t: !s!asdf/transform/concatenate-1.2.0 {forward: []}",
            "Failed to find property 'forward' in a 'asdf/transform/concatenate-1.2.0'.",
        );
    }

    #[test]
    fn a_forward_of_numbers_is_refused_with_the_keymap_error() {
        for class in ["compose-1.2.0", "concatenate-1.2.0", "fix_inputs-1.2.0"] {
            let err = read(&format!(
                "t: !s!asdf/transform/{class} {{forward: [1.0, 2.0]}}"
            ))
            .unwrap_err();
            assert_eq!(err.code(), ErrorCode::Mpger, "{class}");
            assert_eq!(
                err.message(),
                "astMapGet1A(KeyMap): The value of element 1 of KeyMap key \"forward\" cannot \
                 be read using the requested data type.",
                "{class}"
            );
        }
    }

    #[test]
    fn a_fix_inputs_with_no_forward_is_refused() {
        refused(
            "t: !s!asdf/transform/fix_inputs-1.2.0 {name: f}",
            "Failed to find property 'forward' in a 'asdf/transform/fix_inputs-1.2.0'.",
        );
    }

    #[test]
    fn a_fix_inputs_key_naming_no_input_is_refused() {
        refused(
            "t: !s!asdf/transform/fix_inputs-1.2.0
  forward:
  - !s!asdf/transform/remap_axes-1.3.0 {mapping: [0, 1]}
  - {keys: [5], values: [1.0]}",
            "Property 'keys' in a 'asdf/transform/fix_inputs-1.2.0' holds 5, which is not the \
             index of one of the 2 inputs of the transform.",
        );
    }

    #[test]
    fn a_repeated_fix_inputs_key_is_refused() {
        refused(
            "t: !s!asdf/transform/fix_inputs-1.2.0
  forward:
  - !s!asdf/transform/remap_axes-1.3.0 {mapping: [0, 1]}
  - {keys: [0, 0], values: [1.0, 2.0]}",
            "Property 'keys' in a 'asdf/transform/fix_inputs-1.2.0' holds 0 more than once.",
        );
    }

    #[test]
    fn coefficient_rows_past_the_array_are_refused() {
        let row = format!("[{}]", vec!["1.0"; MXORD].join(", "));
        let rows = vec![format!("  - {row}"); MXORD + 1].join("\n");
        refused(
            &format!("t: !s!asdf/transform/polynomial-1.2.0\n  coefficients:\n{rows}"),
            "The coefficients array has 101 rows - no more than 100 are allowed.",
        );
    }

    #[test]
    fn as_many_coefficient_rows_as_the_array_holds_are_read() {
        let row = format!("[{}]", vec!["1.0"; MXORD].join(", "));
        let rows = vec![format!("  - {row}"); MXORD].join("\n");
        let map = read(&format!(
            "t: !s!asdf/transform/polynomial-1.2.0\n  coefficients:\n{rows}"
        ))
        .unwrap();
        assert_eq!((map.nin(), map.nout()), (2, 1));
    }
}
