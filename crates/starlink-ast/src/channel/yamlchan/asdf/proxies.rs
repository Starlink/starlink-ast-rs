// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The ASDF transforms read as a stand-in Mapping: `divide`.
//!
//! AST has no Mapping that divides one transform by another, so a `divide`
//! is read as a compound Mapping that does the same, and the transform's own
//! description is kept in the Mapping's associated KeyMap under the key
//! `PROXY_TYPE` and the keys of its operands, from which a writer can give
//! back the transform rather than the Mappings that stand in for it.
//!
//! A `divide` of transforms A and B copies its inputs to both, applies the
//! two in parallel, interleaves their outputs and divides each output of A
//! by the matching output of B with a MathMap; A and B are kept as
//! `DIVIDE_MAPA` and `DIVIDE_MAPB`.

// C: yamlchan.c `ReadDivide` (:7662).
//
// C stores the operands in the KeyMap by reference, shared with the CmpMap
// that applies them; the port stores copies, which are never changed through
// the KeyMap, so the two cannot be told apart. The copies count towards the
// size of the Mapping (`Size::holding`), as the walks that copy, drop and
// dump it visit them.

use crate::error::{AstResult, ErrorCode};
use crate::keymap::KeyMap;
use crate::keymap::assoc::HasAssocKeyMap;
use crate::mappings::{CmpMap, Composition, DynMapping, MathMap, PermMap};
use crate::serial::AnyObject;

use super::class::get1_a;
use super::simple::{fits_in_series, in_context, series};
use super::{AsdfReader, Nested, Size, expect_class, read_error, read_transform};

/// The function a `divide` applies to each pair of outputs, and its inverse,
/// which is not defined.
// C: DIVIDE_1D_FWD and DIVIDE_1D_INV.
const DIVIDE_1D_FWD: [&str; 1] = ["q=p/r"];
const DIVIDE_1D_INV: [&str; 2] = ["p", "r"];

/// The Mapping the ASDF `divide` transform `km` describes: the outputs of
/// its first transform divided by those of its second, both applied to the
/// same inputs.
// C: ReadDivide (:7662). C reports the wrong length of `forward` and then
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
        // Port-only: `forward` has two values, and `get1_a` has given an
        // error unless both are mappings.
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
fn division_map() -> AstResult<MathMap> {
    let mut mm = MathMap::new(2, 1, &DIVIDE_1D_FWD, &DIVIDE_1D_INV)?;
    mm.set_simp_fi(false);
    mm.set_simp_if(false);
    Ok(mm)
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
            let mut r = AsdfReader {
                preserve_name: false,
            };
            let nested = read_divide(&mut r, sub(&km, "t")).unwrap();
            assert_eq!(nested.size, Size::of(nested.map.as_ref()), "{text}");
        }
    }
}
