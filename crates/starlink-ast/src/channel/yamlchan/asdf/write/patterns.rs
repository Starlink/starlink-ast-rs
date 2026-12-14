// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The sequences of Mappings in a CmpMap that one ASDF transform describes:
//! an `affine` (a MatrixMap of two inputs and a ShiftMap of two axes), a
//! `rotate3d` (an inverted SphMap, a MatrixMap that is a rotation and a
//! SphMap) and a `divide` (the Mappings a `divide` is read as).
//!
//! The CmpMap is flattened into the list of Mappings it applies, in series
//! or in parallel as it combines its own two, each with the direction it is
//! applied in.
//! Each sequence found in the list is replaced by a CmpMap of its Mappings
//! that stands in for it, whose associated KeyMap describes the transform as
//! a Mapping read from ASDF does.
//! A list that is one such CmpMap is written as its transform; a longer one
//! is written as a chain of `compose`s or `concatenate`s, each holding the
//! last and the next Mapping of the list, so that each sequence is written
//! as its transform.
//!
//! The matching follows the C library's, which has these properties, all
//! kept:
//!
//! - The `affine` and `rotate3d` sequences are matched in a list of
//!   Mappings applied in parallel too, and stand in for them as if they were
//!   applied in series: an `affine` then describes Mappings of more axes
//!   than it has, and a MatrixMap of two inputs and some other number of
//!   outputs fails the write with [`ErrorCode::Innco`].
//! - The `divide` sequence is matched by the numbers of inputs and outputs
//!   of the PermMaps that copy the inputs to its two transforms and that
//!   interleave their outputs, whatever the permutations they apply.
//! - The CmpMap that stands in for a sequence, as a Mapping of a longer
//!   list, is applied in the direction of the first Mapping of the
//!   sequence; the writers of an `affine` and of a `rotate3d` described by an
//!   associated KeyMap write the transform whatever the direction of the
//!   Mapping, so it is written as the sequence applies it.
//! - The name of the one transform a CmpMap is written as is the name it
//!   is given, not that of the CmpMap.
//!
//! [`ErrorCode::Innco`]: crate::error::ErrorCode::Innco

// C: yamlchan.c at d1d070fb: `IsAsdfTransform` (:5946), and, called from
// it, `FindRotate3d` (:2901), `FindAffine` (:2664), `FindDivide` (:3092),
// `CompactMapList` (:2847), `CopyProxyKeyMap` (:2619), `GetRefMap` (:1257)
// and `SetNotAsdf` (:12545); with `astMapList` (cmpmap.c:1237) and
// `astMtrEuler` (matrixmap.c:4505).
//
// How C's changes to the Objects map onto the port (see also the module
// doc of `write/mod.rs`):
//
// - C sets each Mapping of the list to the Invert of the list around
//   `astCmpMap` and restores it; the CmpMap keeps the Invert it was given.
//   The port builds each CmpMap from clones with that Invert, keeping the
//   ID of the Mapping, as C's CmpMap holds the Mapping itself.
// - C's `FindDivide` stores copies (`astCopy`) of the operands, which have
//   no ID; the port stores clones, which have none either.
// - `IsAsdfTransform` builds the left-nested chain of new CmpMaps and marks
//   each NOTASDF, so that `WriteCmpMap` writes each as the `compose` or
//   `concatenate` of the last and the next Mapping without matching it
//   again. The port writes that chain directly (`write_chain`), level by
//   level from the innermost, in C's order, with the names C's CmpMaps of the
//   chain give and at the nesting C's recursion through them reaches, and
//   builds no CmpMap for it. The Mappings of the list are written as
//   Mappings nothing is known of, as C's keep their own Proxy.
// - After a failed match `SetNotAsdf` marks the CmpMap and every CmpMap it
//   holds through CmpMaps of either kind; `write_cmpmap` passes
//   `Proxy::NotAsdf` to each CmpMap component instead.
// - C keeps the KeyMap of `GetRefMap` in the YamlChan; the port builds the
//   MathMap again for each match it is needed for.
// - Where C's `astCmpMap` cannot join two Mappings in series, C reports the
//   error and carries on with no other effect, so the port returns at the
//   error.
//
// A chain of more than two Mappings is never rebuilt with CmpMaps in the
// port, so C's checks of their numbers of coordinates are not made: a list
// in series joins, and the CmpMaps standing in for sequences have as many
// inputs as outputs, inverted or not.

use super::super::proxies::division_map;
use super::super::simple::series as series_cmpmap;
use super::mappings::oriented;
use super::{Inverse, MapRef, Part, Proxy, Tree, Writer};
use crate::channel::yamlchan::asdf::DR2D;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::KeyMap;
use crate::keymap::assoc::HasAssocKeyMap;
use crate::mappings::{
    CmpMap, Composition, DynMapping, EulerOrder, Mapping, MathMap, MatrixMap, PermMap, ShiftMap,
    SphMap, simplify,
};
use crate::serial::AnyObject;

use super::leaf::{write_asdf_compose, write_asdf_concatenate};

/// A Mapping of the list a CmpMap is flattened into.
enum Held<'a> {
    /// A Mapping the CmpMap holds.
    Borrowed(&'a dyn Mapping),
    /// A Mapping made in flattening or matching.
    Owned(DynMapping),
}

/// A Mapping of the list a CmpMap is flattened into, with the direction the
/// list applies it in.
pub(super) struct Element<'a> {
    /// The Mapping, with its own Invert.
    held: Held<'a>,
    /// The Invert the list applies the Mapping with.
    // C: the entry of `invert_list`.
    invert: bool,
}

impl Element<'_> {
    /// The Mapping, with its own Invert.
    fn map(&self) -> &dyn Mapping {
        match &self.held {
            Held::Borrowed(map) => *map,
            Held::Owned(map) => map.as_ref(),
        }
    }
}

/// The list of Mappings a CmpMap is written as, the sequences in it each
/// replaced by a CmpMap that stands in for it.
pub(super) struct Chain<'a> {
    /// Whether the Mappings are applied in series, else in parallel.
    series: bool,
    /// The Mappings, at least two.
    elements: Vec<Element<'a>>,
}

/// What matching the sequences of a CmpMap found.
pub(super) enum Matched<'a> {
    /// No sequence, or the CmpMap is known to match none: it is written as
    /// the `compose` or `concatenate` of its components, each CmpMap among
    /// them known to match none.
    Nothing,
    /// The CmpMap is one sequence: the CmpMap that stands in for it, whose
    /// associated KeyMap describes its transform.
    Whole(DynMapping),
    /// The CmpMap holds sequences among other Mappings.
    Chain(Box<Chain<'a>>),
}

/// Find the sequences of Mappings in the CmpMap `map`, of which `proxy` is
/// what is known.
///
/// A CmpMap known to match no sequence matches nothing.
///
/// # Errors
///
/// [`ErrorCode::Innco`] for an `affine` matched in parallel whose MatrixMap
/// does not have two outputs, as in the C library.
// C: IsAsdfTransform (:5946), up to the writing of what it found.
#[inline(never)]
pub(super) fn is_asdf_transform(map: &CmpMap, proxy: Proxy) -> AstResult<Matched<'_>> {
    if proxy == Proxy::NotAsdf {
        return Ok(Matched::Nothing);
    }
    let series = map.composition() == Composition::Series;
    let mut list = Vec::new();
    map_list(map, series, map.is_inverted(), &mut list)?;

    let mut changed = find_rotate3d(&mut list)?;
    changed |= find_affine(&mut list)?;
    changed |= find_divide(series, &mut list)?;

    if !changed {
        return Ok(Matched::Nothing);
    }
    if list.len() == 1 {
        let Some(Element {
            held: Held::Owned(whole),
            ..
        }) = list.pop()
        else {
            return Err(internal(
                "a matched list of one Mapping holds no new CmpMap",
            ));
        };
        return Ok(Matched::Whole(whole));
    }
    Ok(Matched::Chain(Box::new(Chain {
        series,
        elements: list,
    })))
}

/// An internal error of the matching.
fn internal(what: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!("astWrite(YamlChan): {what} (internal AST programming error)."),
    )
}

/// Append to `list` the Mappings `map`, applied with the Invert `invert`,
/// applies in series if `series` is true, else in parallel.
///
/// A CmpMap of that kind that may be simplified is flattened into the
/// Mappings it applies, in the order it applies them; any other Mapping is
/// appended whole.
// C: astMapList (cmpmap.c:1237, and the parent class's, which appends the
// Mapping), as `simplify::flatten` ports it, but keeping each Mapping
// rather than a clone, so that it keeps its ID and its own Invert as C's
// pointer does. A class that overrides astMapList (a Prism) is flattened by
// `simplify::flatten`, whose clones are given back their own Invert.
fn map_list<'a>(
    map: &'a dyn Mapping,
    series: bool,
    invert: bool,
    list: &mut Vec<Element<'a>>,
) -> AstResult<()> {
    let kind = if series {
        Composition::Series
    } else {
        Composition::Parallel
    };
    if let Some(cmp) = map.as_any().downcast_ref::<CmpMap>()
        && cmp.composition() == kind
        && !map.do_not_simplify()
    {
        // The Invert values the CmpMap was made with, applied to the CmpMap
        // applied with `invert`; inverted in series the second applies
        // first.
        let invert1 = cmp.inv_a() != invert;
        let invert2 = cmp.inv_b() != invert;
        if series && invert {
            map_list(cmp.second(), series, invert2, list)?;
            map_list(cmp.first(), series, invert1, list)?;
        } else {
            map_list(cmp.first(), series, invert1, list)?;
            map_list(cmp.second(), series, invert2, list)?;
        }
        return Ok(());
    }
    if let Some(components) = map.map_list_decompose(invert != map.is_inverted(), series) {
        for (component, component_invert) in components {
            for (mut leaf, applied, own) in
                simplify::flatten(component.as_ref(), component_invert, series)?
            {
                leaf.set_invert(own);
                list.push(Element {
                    held: Held::Owned(leaf),
                    invert: applied,
                });
            }
        }
        return Ok(());
    }
    list.push(Element {
        held: Held::Borrowed(map),
        invert,
    });
    Ok(())
}

/// A clone of `map` with the Invert `invert` and `map`'s ID: the Mapping a
/// CmpMap of C's holds, whose Invert C sets around making it.
fn with_invert(map: &dyn Mapping, invert: bool) -> DynMapping {
    let mut copy = map.clone_box();
    copy.set_invert(invert);
    if map.test_id() {
        copy.set_id(map.id());
    }
    copy
}

/// The CmpMap applying `maps` in series, each with the Invert it is given,
/// whose associated KeyMap is `summary`.
///
/// # Errors
///
/// [`ErrorCode::Innco`] if two Mappings cannot be joined in series, with the
/// C library's message.
// C: the astCmpMap calls of the Find* functions and CopyProxyKeyMap (:2619).
fn stand_in(maps: &[(&dyn Mapping, bool)], summary: KeyMap) -> AstResult<Element<'static>> {
    let mut joined = with_invert(maps[0].0, maps[0].1);
    for &(map, invert) in &maps[1..] {
        joined = Box::new(series_cmpmap(joined, with_invert(map, invert))?);
    }
    *joined.assoc_keymap_mut().get_or_create() = summary;
    Ok(Element {
        held: Held::Owned(joined),
        invert: maps[0].1,
    })
}

/// Replace each run of `width` Mappings of `list` that `matched` finds to be
/// a sequence by the Mapping it gives, scanning from the start and going on
/// after each sequence found; whether any was found.
///
/// The Mapping standing in for a sequence keeps the Invert the list gave
/// the first Mapping of the sequence.
// C: the loops of the Find* functions and CompactMapList (:2847), which
// keeps that Invert for the slot of the first Mapping.
fn replace_runs<'a>(
    list: &mut Vec<Element<'a>>,
    width: usize,
    mut matched: impl FnMut(&[Element<'a>]) -> AstResult<Option<Element<'static>>>,
) -> AstResult<bool> {
    let mut found = Vec::new();
    let mut i = 0;
    while i + width <= list.len() {
        if let Some(element) = matched(&list[i..i + width])? {
            found.push((i, element));
            i += width;
        } else {
            i += 1;
        }
    }
    if found.is_empty() {
        return Ok(false);
    }
    let old = std::mem::take(list);
    let mut found = found.into_iter().peekable();
    let mut skip = 0;
    for (i, element) in old.into_iter().enumerate() {
        if skip > 0 {
            skip -= 1;
        } else if found.peek().is_some_and(|(start, _)| *start == i) {
            let (_, mut stand) = found.next().expect("peeked");
            // The list applies the CmpMap with the Invert of the Mapping it
            // replaces in the slot.
            stand.invert = element.invert;
            list.push(stand);
            skip = width - 1;
        } else {
            list.push(element);
        }
    }
    Ok(true)
}

/// Replace each SphMap, MatrixMap and SphMap of `list` that make a rotation
/// of the sphere, the first SphMap inverted and the second not, by a CmpMap
/// whose associated KeyMap holds the Euler angles of the rotation, in
/// degrees; whether any was found.
// C: FindRotate3d (:2901). C does not test whether the list is in series.
fn find_rotate3d(list: &mut Vec<Element<'_>>) -> AstResult<bool> {
    replace_runs(list, 3, |run| {
        let [sph0, mtx, sph2] = run else {
            return Ok(None);
        };
        let Some(matrix) = mtx.map().as_any().downcast_ref::<MatrixMap>() else {
            return Ok(None);
        };
        if !sph0.map().as_any().is::<SphMap>() || !sph2.map().as_any().is::<SphMap>() {
            return Ok(None);
        }
        if !sph0.invert || sph2.invert {
            return Ok(None);
        }
        let held = oriented(matrix, mtx.invert);
        let applied = held
            .as_deref()
            .and_then(|m| m.as_any().downcast_ref::<MatrixMap>())
            .unwrap_or(matrix);
        let Some(angles) = applied.mtr_euler(EulerOrder::Xzx) else {
            return Ok(None);
        };
        let angles = angles.map(|a| a * DR2D);
        let mut summary = KeyMap::new();
        summary.put_0c("PROXY_TYPE", "rotate3d", None)?;
        summary.put_1d("ANGLES", &angles, None)?;
        stand_in(
            &[
                (sph0.map(), true),
                (matrix, mtx.invert),
                (sph2.map(), false),
            ],
            summary,
        )
        .map(Some)
    })
}

/// Replace each MatrixMap of two inputs followed by a ShiftMap of two axes
/// in `list` by a CmpMap whose associated KeyMap holds the matrix and the
/// shifts of the `affine` they make; whether any was found.
///
/// The MatrixMap must have a matrix for the direction the list applies it
/// in.
///
/// # Errors
///
/// [`ErrorCode::Innco`] if the MatrixMap does not have two outputs.
// C: FindAffine (:2664). C does not test whether the list is in series, or
// the number of outputs of the MatrixMap.
fn find_affine(list: &mut Vec<Element<'_>>) -> AstResult<bool> {
    replace_runs(list, 2, |run| {
        let [mtx, shift] = run else {
            return Ok(None);
        };
        let Some(matrix) = mtx.map().as_any().downcast_ref::<MatrixMap>() else {
            return Ok(None);
        };
        let Some(shiftmap) = shift.map().as_any().downcast_ref::<ShiftMap>() else {
            return Ok(None);
        };
        // An ASDF affine has two axes.
        if matrix.nin() != 2 || shiftmap.nin() != 2 || shiftmap.nout() != 2 {
            return Ok(None);
        }
        let Some(elements) = matrix.expanded(mtx.invert) else {
            return Ok(None);
        };
        // The shifts applied with the ShiftMap's Invert, and the first four
        // elements of the matrix applied with the MatrixMap's, row by row.
        let sign = if shift.invert { -1.0 } else { 1.0 };
        let shifts: Vec<f64> = shiftmap.shifts().iter().take(2).map(|s| s * sign).collect();
        let elements: Vec<f64> = elements.iter().copied().take(4).collect();
        let mut summary = KeyMap::new();
        summary.put_0c("PROXY_TYPE", "affine", None)?;
        summary.put_1d("AFFINE_SHIFT", &shifts, None)?;
        summary.put_1d("AFFINE_MATRIX", &elements, None)?;
        stand_in(&[(matrix, mtx.invert), (shiftmap, shift.invert)], summary).map(Some)
    })
}

/// Whether `map` can be the PermMap of a `divide` that copies each of its
/// `nin` inputs to the two transforms.
// C: the tests of the ForkMap in FindDivide (:3189-3194), which test the
// numbers of inputs and outputs and not the permutation.
fn is_fork(map: &PermMap, invert: bool, nin: usize) -> bool {
    !invert && map.nout() == 2 * nin
}

/// Whether `map` can be the PermMap of a `divide` that interleaves the
/// `nout` outputs of each of its two transforms.
// C: the tests of the IntrlvMap in FindDivide (:3209-3213), which test the
// numbers of inputs and outputs and not the permutation.
fn is_interleave(map: &PermMap, nout: usize) -> bool {
    map.nin() == 2 * nout && map.nout() == 2 * nout
}

/// Replace each run of four Mappings of `list` that is the Mappings a
/// `divide` is read as (a PermMap copying the inputs to the two transforms,
/// the two in parallel, a PermMap interleaving their outputs, and MathMaps
/// dividing each pair in parallel) by a CmpMap whose associated KeyMap holds
/// copies of the two transforms in the directions the run applies them;
/// whether any was found.
///
/// Only a list in series is searched.
// C: FindDivide (:3092). Each test is of the Mapping with its own Invert,
// as C's are, but where C says otherwise.
fn find_divide(series: bool, list: &mut Vec<Element<'_>>) -> AstResult<bool> {
    if !series {
        return Ok(false);
    }
    replace_runs(list, 4, |run| {
        let [fork, ab, intrlv, div] = run else {
            return Ok(None);
        };

        let Some(forkmap) = fork.map().as_any().downcast_ref::<PermMap>() else {
            return Ok(None);
        };
        let nin = forkmap.nin();
        if !is_fork(forkmap, fork.invert, nin) {
            return Ok(None);
        }

        // The parallel CmpMap of the two transforms, in the direction the
        // list applies it, the opposite of its own if `flip`.
        let Some(abmap) = ab.map().as_any().downcast_ref::<CmpMap>() else {
            return Ok(None);
        };
        if abmap.composition() != Composition::Parallel {
            return Ok(None);
        }
        let flip = abmap.is_inverted() != ab.invert;
        let (ab_nin, ab_nout) = if flip {
            (abmap.nout(), abmap.nin())
        } else {
            (abmap.nin(), abmap.nout())
        };
        if ab_nin != 2 * nin || ab_nout % 2 != 0 {
            return Ok(None);
        }
        let nout = ab_nout / 2;

        let Some(intrlvmap) = intrlv.map().as_any().downcast_ref::<PermMap>() else {
            return Ok(None);
        };
        if !is_interleave(intrlvmap, nout) {
            return Ok(None);
        }

        let Some(divmap) = div.map().as_any().downcast_ref::<CmpMap>() else {
            return Ok(None);
        };
        if divmap.composition() != Composition::Parallel
            || divmap.nin() != 2 * nout
            || divmap.nout() != nout
        {
            return Ok(None);
        }

        // Each of the Mappings the MathMaps are flattened into, with its own
        // Invert, divides its first input by its second.
        // C: GetRefMap (:1257) for REFMAP_DIVIDE_1D.
        let reference = division_map()?;
        let mut leaves = Vec::new();
        map_list(divmap, false, div.invert, &mut leaves)?;
        let all_divide = leaves.len() == nout
            && leaves
                .iter()
                .all(|leaf| leaf.map().as_any().is::<MathMap>() && leaf.map().equal(&reference));
        if !all_divide {
            return Ok(None);
        }

        // The two transforms, with the Invert values the parallel CmpMap
        // applies them with in the direction the list applies it.
        let (parts, _) = abmap.decompose();
        let (inv_a, inv_b) = (parts.invert1 != flip, parts.invert2 != flip);
        let mut copy_a = parts.map1.clone_box();
        copy_a.set_invert(inv_a);
        let mut copy_b = parts.map2.clone_box();
        copy_b.set_invert(inv_b);
        let (Some(copy_a), Some(copy_b)) = (
            AnyObject::from_mapping(copy_a.as_ref()),
            AnyObject::from_mapping(copy_b.as_ref()),
        ) else {
            return Err(internal(
                "a divide's transform cannot be stored in a KeyMap",
            ));
        };
        let mut summary = KeyMap::new();
        summary.put_0c("PROXY_TYPE", "divide", None)?;
        summary.put_0a("DIVIDE_MAPA", copy_a, None)?;
        summary.put_0a("DIVIDE_MAPB", copy_b, None)?;
        stand_in(
            &[
                (forkmap, fork.invert),
                (abmap, ab.invert),
                (intrlvmap, intrlv.invert),
                (divmap, div.invert),
            ],
            summary,
        )
        .map(Some)
    })
}

/// The `compose` or `concatenate` of the Mappings of `chain`, each joined to
/// those before it, with the custom inverse `mapinv` and the name `name` on
/// the outermost.
///
/// A `concatenate` named as a scaling between radians and degrees passes its
/// name to the transforms it holds, and each inner `concatenate` takes it as
/// its own.
// C: WriteCmpMap (:16525) of the chain IsAsdfTransform builds, each of whose
// CmpMaps holds the CmpMap of the Mappings before the last and the last,
// and recursing through WriteAsdfCompose or WriteAsdfConcatenate and
// WriteMapping into the CmpMaps, which are marked NOTASDF and named by the
// name they are given. The port writes the Mappings in the order C reaches
// them, the first two first, and joins each to the transform of those
// before it, each at the nesting C's recursion writes it at.
#[inline(never)]
pub(super) fn write_chain(
    w: &mut Writer,
    chain: Chain<'_>,
    mapinv: Inverse<'_>,
    name: Option<&str>,
) -> AstResult<Option<Tree>> {
    let Chain { series, elements } = chain;
    let n = elements.len();
    // The name each inner CmpMap of the chain is given, and the name each
    // Mapping is written with.
    let inner = if series {
        None
    } else {
        name.filter(|n| ["AST__DR2D", "AST__DD2R"].contains(n))
    };
    let mut mapinv = Some(mapinv);
    let mut joined: Option<Tree> = None;
    for (k, element) in elements.into_iter().enumerate() {
        // The levels of CmpMaps of the chain above the Mapping: the first
        // two are in the innermost, and each after them a level higher.
        let levels = if k == 0 { n - 2 } else { n - 1 - k };
        let held = oriented(element.map(), element.invert);
        let map = MapRef {
            map: held.as_deref().unwrap_or(element.map()),
            proxy: Proxy::Unset,
        };
        let km = w.write_mapping_below(levels, map, None, inner)?;
        if k == 0 {
            joined = km;
            continue;
        }
        let (this_inverse, this_name) = if k == n - 1 {
            (mapinv.take().flatten(), name)
        } else {
            (None, inner)
        };
        joined = match (joined, km) {
            (Some(first), Some(next)) => {
                let (first, next) = (Part::KeyMap(first), Part::KeyMap(next));
                if series {
                    write_asdf_compose(w, first, next, this_inverse, this_name)?
                } else {
                    write_asdf_concatenate(w, first, next, this_inverse, this_name)?
                }
            }
            _ => None,
        };
    }
    Ok(joined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mappings::ZoomMap;

    fn zoom(f: f64) -> DynMapping {
        Box::new(ZoomMap::new(1, f).unwrap())
    }

    /// The factors and Invert values of a list of ZoomMaps.
    fn zooms(list: &[Element<'_>]) -> Vec<(f64, bool, bool)> {
        list.iter()
            .map(|e| {
                let z = e.map().as_any().downcast_ref::<ZoomMap>().unwrap();
                (z.zoom(), z.is_inverted(), e.invert)
            })
            .collect()
    }

    #[test]
    fn map_list_keeps_each_mapping_with_its_own_invert() {
        // ((z2 . z3^-1) . z5)^-1, the middle ZoomMap inverted after it was
        // put into the CmpMap.
        let mut z3 = ZoomMap::new(1, 3.0).unwrap();
        z3.invert();
        let mut inner = CmpMap::new(zoom(2.0), Box::new(z3), Composition::Series).unwrap();
        inner.set_id("inner");
        let mut map = CmpMap::new(Box::new(inner), zoom(5.0), Composition::Series).unwrap();
        map.invert();
        let mut list = Vec::new();
        map_list(&map, true, map.is_inverted(), &mut list).unwrap();
        assert_eq!(
            zooms(&list),
            vec![(5.0, false, true), (3.0, true, false), (2.0, false, true)]
        );
        // Each is the Mapping the CmpMap holds, not a copy.
        assert!(list.iter().all(|e| matches!(e.held, Held::Borrowed(_))));
    }

    #[test]
    fn map_list_does_not_flatten_the_other_kind_or_a_named_cmpmap() {
        let parallel = CmpMap::new(zoom(2.0), zoom(3.0), Composition::Parallel).unwrap();
        let zoom2 = |f| -> DynMapping { Box::new(ZoomMap::new(2, f).unwrap()) };
        let mut named = CmpMap::new(zoom2(5.0), zoom2(7.0), Composition::Series).unwrap();
        named.set_ident("keep");
        let map = CmpMap::new(Box::new(parallel), Box::new(named), Composition::Series).unwrap();
        let mut list = Vec::new();
        map_list(&map, true, false, &mut list).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|e| e.map().as_any().is::<CmpMap>()));
        let mut list = Vec::new();
        map_list(&map, false, false, &mut list).unwrap();
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn replace_runs_scans_on_after_each_match_and_keeps_the_first_invert() {
        let maps: Vec<DynMapping> = (1..=5).map(|i| zoom(f64::from(i))).collect();
        let mut list: Vec<Element<'_>> = maps
            .iter()
            .enumerate()
            .map(|(i, m)| Element {
                held: Held::Borrowed(m.as_ref()),
                invert: i % 2 == 0,
            })
            .collect();
        // Every pair whose first factor is odd: (1, 2) and (3, 4), not (2, 3).
        let found = replace_runs(&mut list, 2, |run| {
            let z = run[0].map().as_any().downcast_ref::<ZoomMap>().unwrap();
            Ok((z.zoom() as i32 % 2 == 1).then(|| Element {
                held: Held::Owned(zoom(10.0 * z.zoom())),
                invert: false,
            }))
        })
        .unwrap();
        assert!(found);
        assert_eq!(
            zooms(&list),
            vec![(10.0, false, true), (30.0, false, true), (5.0, false, true)]
        );
        assert!(!replace_runs(&mut list, 2, |_| Ok(None)).unwrap());
        assert_eq!(list.len(), 3);
    }
}
