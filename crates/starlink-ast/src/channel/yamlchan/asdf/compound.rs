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

// C: yamlchan.c `ReadCompose` (:7306), `ReadConcatenate` (:7407),
// `ReadFixInputs` (:7890), `ReadPoly` (:8779), `ReadPolynomial` (:9096),
// `ReadOrthoPolynomial` (:8634) and the helper `IsPolyMap` (:5890). The
// fold of an explicit inverse into its transform is in `ReadTransform`,
// ported in `mod.rs`.
//
// Several inputs crash the C library (see PLAN.md §6):
// - a `compose` or `concatenate` with no transforms: C reports that
//   `forward` is missing and then reads the first element of an array it
//   did not allocate; the port returns the error C reports;
// - a `compose`, `concatenate` or `fix_inputs` whose `forward` holds
//   something other than transforms, or a `fix_inputs` with no `forward`: C
//   reports the error and then annuls pointers it never set; the port
//   returns the error C reports.
// For the others the port returns an error with a message no C error has,
// ending "this port does not read it":
// - a `fix_inputs` key that is outside the inputs of its transform, or
//   repeated: C writes outside its permutation arrays;
// - a `polynomial` or `ortho_polynomial` whose coefficients are a sequence
//   of sequences holding more than MXORD*MXORD values: C writes them past
//   the end of its array of that size.

use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::KeyMap;
use crate::mappings::simplify::flatten;
use crate::mappings::{
    ChebyMap, CmpMap, Composition, DynMapping, Mapping, PermMap, PolyMap, PolyTerm,
    SimplifyOutcome, UnitMap, WinMap,
};

use super::class::{get0_a, get1_a, get1_d, get1_i, is_a};
use super::simple::{in_context, required, series};
use super::values::{NdArray, get_quantity_v, get_sequence, read_ndarray};
use super::{AsdfReader, MXDIM, check_ncoord, expect_class, read_error, read_transform};

/// The most coefficients a row of a polynomial's coefficients may hold, and
/// the most rows, when they are given as a sequence of sequences.
// C: MXORD.
const MXORD: usize = 100;

/// The `int` C holds a count in.
fn c_int(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// The C `int` of an axis length of an array read from a document.
fn c_dim(dim: usize) -> i32 {
    // The length is C's `int` sign-extended, so truncation recovers it.
    dim as u64 as i32
}

/// The error for an input the C library crashes on, which the port refuses.
fn not_read(text: &str) -> AstError {
    read_error(
        ErrorCode::Byaml,
        &format!("{text}; this port does not read it."),
    )
}

/// The transforms of the `forward` property of `km`, an ASDF `class`, at
/// least one of them.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if `forward` is absent or holds no transforms, and
/// the KeyMap's error if it holds something else.
// C: the reading of `forward` in ReadCompose and ReadConcatenate, which
// read the first transform even when `forward` holds none, after Get1A has
// reported it missing.
fn forward_transforms<'a>(km: &'a KeyMap, class: &str) -> AstResult<Vec<&'a KeyMap>> {
    let nmap = if km.map_has_key("forward")? {
        km.map_length("forward")?
    } else {
        0
    };
    let maps = get1_a(km, "forward", false, c_int(nmap))?.unwrap_or_default();
    if maps.is_empty() {
        return Err(not_read(&format!(
            "The 'forward' property of an ASDF {class} holds no transforms"
        )));
    }
    Ok(maps)
}

/// The Mapping the ASDF `compose` transform `km` describes: its transforms
/// applied in series, or the one PolyMap or ChebyMap they are equivalent to.
// C: ReadCompose (:7306).
pub(super) fn read_compose(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
    in_context("compose", read_compose_inner(r, km))
}

fn read_compose_inner(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "compose", |class| {
        format!("Expected KeyMap to hold an ASDF compose but got a {class}")
    })?;
    let maps = forward_transforms(km, "compose")?;
    let mut result = read_transform(r, maps[0])?;
    for sub in &maps[1..] {
        let next = read_transform(r, sub)?;
        result = Box::new(series(result, next)?);
    }
    is_poly_map(result)
}

/// The Mapping the ASDF `concatenate` transform `km` describes: its
/// transforms applied in parallel, simplified if that gives a single
/// Mapping that is not a CmpMap.
// C: ReadConcatenate (:7407).
pub(super) fn read_concatenate(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
    in_context("concatenate", read_concatenate_inner(r, km))
}

fn read_concatenate_inner(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "concatenate", |class| {
        format!("Expected KeyMap to hold an ASDF concatenate but got a {class}")
    })?;
    let maps = forward_transforms(km, "concatenate")?;
    let mut result = read_transform(r, maps[0])?;
    for sub in &maps[1..] {
        let next = read_transform(r, sub)?;
        result = Box::new(CmpMap::new(result, next, Composition::Parallel)?);
    }
    let (smap, result) = simplify_keeping(result)?;
    if smap.as_any().is::<CmpMap>() {
        Ok(result)
    } else {
        Ok(smap)
    }
}

/// C's `astSimplify( map )` by a caller that keeps `map`: the simplified
/// Mapping, and `map` as the caller then holds it.
///
/// C returns `map` itself when nothing reduces, so the record that it has
/// been simplified is then on `map`; when something reduces, the records the
/// reduction wrote on `map`'s components stay on them.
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
/// [`ErrorCode::Byaml`] if the stored array is shorter than that.
// C: astGetOutPerm and astGetInPerm (permmap.c:596, :519), which copy the
// array the PermMap was made with but size the copy by its Nout or Nin,
// which an inverted PermMap swaps; a copy longer than the array reads past
// its end, which the port refuses (PLAN.md §6).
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
            None => Err(not_read(&format!(
                "An inverted PermMap of {} {} holds {} values in its {} permutation",
                n,
                if out { "outputs" } else { "inputs" },
                stored.len(),
                if out { "forward" } else { "inverse" },
            ))),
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

    /// C's astPolyCoeffs.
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
// C: IsPolyMap (:5890).
fn is_poly_map(map: DynMapping) -> AstResult<DynMapping> {
    let Some(cmp) = map.as_any().downcast_ref::<CmpMap>() else {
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
    if ischeby {
        Ok(Box::new(ChebyMap::new(
            nin_perm, nmap, &terms, None, &lbnd, &ubnd, None, None,
        )?))
    } else {
        Ok(Box::new(PolyMap::new(nin_perm, nmap, &terms, None)?))
    }
}

/// The Mapping the ASDF `fix_inputs` transform `km` describes: its
/// transform, with the inputs its `keys` name fixed at its `values` by a
/// PermMap in front of it.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if `km` is not a fix_inputs, if `forward` does not
/// hold the transform and the keys and values, if the keys and values
/// differ in number, or if a key repeats another or names no input of the
/// transform.
// C: ReadFixInputs (:7890).
pub(super) fn read_fix_inputs(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
    in_context("fix_inputs", read_fix_inputs_inner(r, km))
}

fn read_fix_inputs_inner(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "fix_inputs", |class| {
        format!("Expected KeyMap to hold an ASDF fix_inputs but got a {class}")
    })?;
    let subkm = get1_a(km, "forward", false, -2)?.unwrap_or_default();
    let (Some(transform), Some(fixed)) = (subkm.first(), subkm.get(1)) else {
        return Err(read_error(
            ErrorCode::Inter,
            "A fix_inputs 'forward' has the wrong length (internal AST programming error).",
        ));
    };
    let map = read_transform(r, transform)?;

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

    // The PermMap's outputs are the transform's inputs; each fixed one takes
    // its value, and the others take the PermMap's inputs in order.
    let nout = map.nin();
    const UNSET: i64 = i64::MIN;
    let mut outperm = vec![UNSET; nout];
    for (ikey, &key) in keys.iter().enumerate() {
        // C writes outside its arrays for a key naming no input, and for a
        // repeated key, which leaves more inputs to feed than it has room for.
        let slot = usize::try_from(key)
            .ok()
            .and_then(|k| outperm.get_mut(k))
            .filter(|slot| **slot == UNSET);
        let Some(slot) = slot else {
            return Err(not_read(&format!(
                "The key {key} of an ASDF fix_inputs repeats another or names no input of its \
                 transform of {nout} inputs"
            )));
        };
        *slot = -(ikey as i64 + 1);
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
    Ok(Box::new(series(Box::new(pmap), map)?))
}

/// The Mapping the ASDF `polynomial` transform `km` describes.
// C: ReadPolynomial (:9096).
pub(super) fn read_polynomial(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
    in_context("polynomial", read_polynomial_inner(r, km))
}

fn read_polynomial_inner(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "polynomial", |class| {
        format!("Expected KeyMap to hold an ASDF polynomial but got a {class}")
    })?;
    read_poly(r, km, false)
}

/// The Mapping the ASDF `ortho_polynomial` transform `km` describes.
// C: ReadOrthoPolynomial (:8634).
pub(super) fn read_ortho_polynomial(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
    in_context("ortho_polynomial", read_ortho_polynomial_inner(r, km))
}

fn read_ortho_polynomial_inner(r: &mut AsdfReader<'_>, km: &KeyMap) -> AstResult<DynMapping> {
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
        let Some(row) = get1_d(subkm, &rowname, true, MXORD as i32)? else {
            break;
        };
        // C reads each row into an array of MXORD*MXORD values with no
        // check that it fits.
        if cofs.len() + row.len() > MXORD * MXORD {
            return Err(not_read(&format!(
                "The coefficients of an ASDF polynomial hold more than {} values",
                MXORD * MXORD
            )));
        }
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
/// one or two axes, or have rows of differing lengths, or if the domain or
/// window is not one pair of values per input.
// C: ReadPoly (:8779).
//
// For an ortho_polynomial C builds the ChebyMap that has the domain only
// when the window is [-1,1] on each axis; it compares both axes, and for a
// polynomial of one input with a window it compares the second axis of the
// window, which it never set (PLAN.md §6). The port takes that axis to
// differ from [-1,1], which is what C did where the corpus was captured.
// Otherwise C gives the ChebyMap the box [-1,1] and maps onto it with a
// WinMap, which it builds from the corners it has just reset to [-1,1]
// rather than from the domain, so the domain is lost
// (docs/issues/c-library-quirks.md); the port does the same.
pub(super) fn read_poly(
    _r: &mut AsdfReader<'_>,
    km: &KeyMap,
    is_ortho: bool,
) -> AstResult<DynMapping> {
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

    // The second axis of a window of one input is never set; see above.
    let second_axis_unit = window.is_none() || (ndim == 2 && outa[1] == -1.0 && outb[1] == 1.0);
    if is_ortho && outa[0] == -1.0 && outb[0] == 1.0 && second_axis_unit {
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
    use std::marker::PhantomData;

    use super::super::test_support::{sub, tree};
    use super::*;

    fn read(text: &str) -> AstResult<DynMapping> {
        let km = tree(text);
        let mut r = AsdfReader {
            preserve_name: false,
            _read: PhantomData,
        };
        read_transform(&mut r, sub(&km, "t"))
    }

    fn refused(text: &str, message: &str) {
        let err = read(text).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(err.message(), format!("astRead(YamlChan): {message}"));
    }

    /// C reports the missing transforms and then reads past the array it
    /// did not allocate for them; the port stops at the report.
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

    /// C reports that the entries cannot be read as KeyMaps and then annuls
    /// the uninitialised pointers it read them into; the port stops at the
    /// report.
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

    /// C reports the missing `forward` and then annuls the uninitialised
    /// pointers it would have read into; the port stops at the report.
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
            "The key 5 of an ASDF fix_inputs repeats another or names no input of its transform \
             of 2 inputs; this port does not read it.",
        );
    }

    #[test]
    fn a_repeated_fix_inputs_key_is_refused() {
        refused(
            "t: !s!asdf/transform/fix_inputs-1.2.0
  forward:
  - !s!asdf/transform/remap_axes-1.3.0 {mapping: [0, 1]}
  - {keys: [0, 0], values: [1.0, 2.0]}",
            "The key 0 of an ASDF fix_inputs repeats another or names no input of its transform \
             of 2 inputs; this port does not read it.",
        );
    }

    #[test]
    fn coefficient_rows_past_the_array_are_refused() {
        let row = format!("[{}]", vec!["1.0"; MXORD].join(", "));
        let rows = vec![format!("  - {row}"); MXORD + 1].join("\n");
        refused(
            &format!("t: !s!asdf/transform/polynomial-1.2.0\n  coefficients:\n{rows}"),
            "The coefficients of an ASDF polynomial hold more than 10000 values; this port does \
             not read it.",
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

    /// The inverse of an inverted PermMap whose inverse permutation is
    /// shorter than its outputs, folded into a PermMap's inverse.
    #[test]
    fn a_fold_reading_past_a_permutation_is_refused() {
        refused(
            "t: !s!asdf/transform/constant-1.4.0
  dimensions: 2
  value: 1.0
  inverse: !s!asdf/transform/remap_axes-1.3.0
    mapping: [0, 0]
    inverse: !s!asdf/transform/constant-1.4.0 {dimensions: 2, value: 3.0}",
            "An inverted PermMap of 2 inputs holds 1 values in its inverse permutation; this \
             port does not read it.",
        );
    }
}
