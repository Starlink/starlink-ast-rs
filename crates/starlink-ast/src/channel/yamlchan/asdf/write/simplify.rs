// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The simplification of the transform of a GWCS step: the scalings between
//! radians and degrees that the step adds around the transform of its
//! Mapping are cancelled against each other, or absorbed into the transform
//! beside them, and identities are removed.
//!
//! It works on the KeyMaps of the tree alone.
//! A scaling is recognised by its name, `AST__DR2D` (radians to degrees) or
//! `AST__DD2R` (degrees to radians), which the writer of a ZoomMap gives any
//! ZoomMap of either factor, and a transform of the Mapping may carry if its
//! Mapping is so named.
//! It is a `scale`, or a `concatenate` of two scalings in the same
//! direction, and has no custom inverse: a transform with one does
//! something else in its inverse direction, which cancelling or merging it
//! would lose.
//! Nor is an identity with a custom inverse removed.
//! A `compose` is flattened into the list of transforms it applies in
//! series (a `compose` with a custom inverse is flattened only at the top),
//! and if anything is simplified the list is joined again as a chain of
//! `compose`s, each holding the chain so far and the next transform.
//! A transform that is unchanged is left as it is, and a KeyMap of the tree
//! is never changed in place: a transform that is changed is a changed copy.

// C: yamlchan.c at 37b056e8: `SimplifyAsdf` (:13559), `ExpandAsdf` (:2702),
// `MergeAsdf` (:7232) and `AsdfConversionAxes` (:13484). C replaces the
// KeyMap pointer it is given when it simplifies; `simplify` returns the
// replacement, or `None` where C leaves the pointer as it is. C's list of
// KeyMap pointers holds clones of the pointers to the KeyMaps of the tree;
// the port's borrows them, and clones a KeyMap only to put it into a new
// one. C changes a KeyMap only after `astCopy`, a deep copy.

use super::leaf::{write_asdf_compose, write_asdf_concatenate, write_asdf_identity};
use super::tree::store_0c;
use super::{Part, Tree, Writer};
use crate::channel::yamlchan::asdf::{DD2R, DR2D, MXDIM};
use crate::channel::yamlchan::emit::YAMLTAG;
use crate::constants::MAX_YAML_WRITE_STEP_DEPTH;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::KeyMap;
use crate::serial::AnyObject;

/// An internal error of the simplification.
fn internal(what: &str) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!("astWrite(YamlChan): {what} (internal AST programming error)."),
    )
}

/// A transform of the list a `compose` is flattened into: one of the tree,
/// or one made by the simplification.
enum Slot<'a> {
    /// A transform of the tree.
    Shared(&'a KeyMap),
    /// A transform the simplification made.
    Owned(Tree),
}

impl Slot<'_> {
    /// The KeyMap of the transform.
    fn km(&self) -> &KeyMap {
        match self {
            Slot::Shared(km) => km,
            Slot::Owned(km) => km,
        }
    }

    /// The KeyMap of the transform, to put into another.
    fn into_tree(self) -> Tree {
        match self {
            Slot::Shared(km) => Box::new(km.clone()),
            Slot::Owned(km) => km,
        }
    }
}

/// The tag of the ASDF object `km`, or `None` if it has none.
fn tag_of(km: &KeyMap) -> AstResult<Option<String>> {
    km.get_0c(YAMLTAG)
}

/// The `name` of the transform `km`, if it has one.
fn name_of(km: &KeyMap) -> AstResult<Option<String>> {
    km.get_0c("name")
}

/// The custom inverse of the transform `km`, if it has one.
fn inverse_of(km: &KeyMap) -> Option<&KeyMap> {
    match km.object("inverse") {
        Some(AnyObject::KeyMap(inv)) => Some(inv),
        _ => None,
    }
}

/// The two transforms of the `forward` list of the `compose` or
/// `concatenate` `km`, the `what` of whose errors is `class` in `function`.
fn forward_of<'a>(km: &'a KeyMap, class: &str, function: &str) -> AstResult<[&'a KeyMap; 2]> {
    let Some((nel, tr)) = km.entry_view("forward") else {
        return Err(internal(&format!(
            "Supplied ASDF {class} has no 'forward' component in {function}"
        )));
    };
    match tr[..] {
        [tr0, tr1] if nel == 2 => Ok([tr0, tr1]),
        _ => Err(internal(&format!(
            "Supplied ASDF {class} has unxepcted number ({}) of forward transforms \
             in {function}",
            nel.min(2)
        ))),
    }
}

/// How deeply the KeyMaps of `km` nest: 1 for a KeyMap that holds no other.
pub(super) fn tree_depth(km: &KeyMap) -> usize {
    let mut depth = 0;
    let mut pending = vec![(km, 1)];
    while let Some((km, level)) = pending.pop() {
        depth = depth.max(level);
        for (_, held) in km.entry_views() {
            pending.extend(held.into_iter().map(|h| (h, level + 1)));
        }
    }
    depth
}

/// How deeply a transform holding `tr0`, `tr1` and the custom inverse
/// `inv`, if given, nests below its own level.
fn pair_depth(tr0: &KeyMap, tr1: &KeyMap, inv: Option<&KeyMap>) -> usize {
    tree_depth(tr0)
        .max(tree_depth(tr1))
        .max(inv.map_or(0, tree_depth))
}

/// Refuse a transform that would nest `depth` deep, more deeply than
/// [`MAX_YAML_WRITE_STEP_DEPTH`].
// Port-only limit: C joins the transforms however many there are.
fn check_depth(depth: usize) -> AstResult<()> {
    if depth > MAX_YAML_WRITE_STEP_DEPTH {
        return Err(step_depth_error());
    }
    Ok(())
}

/// The error of a step whose transform would nest, simplified, more deeply
/// than the writers allow.
pub(super) fn step_depth_error() -> AstError {
    AstError::new(
        ErrorCode::Yaml,
        format!(
            "astWrite(YamlChan): A step whose transform nests more than \
             {MAX_YAML_WRITE_STEP_DEPTH} deep when simplified cannot be written."
        ),
    )
}

/// The transform `tree`, simplified, and whether anything was simplified.
///
/// # Errors
///
/// [`ErrorCode::Yaml`](crate::error::ErrorCode::Yaml) for a transform that
/// would nest, simplified, more deeply than [`MAX_YAML_WRITE_STEP_DEPTH`],
/// before it is made.
// C: SimplifyAsdf (:13559).
pub(super) fn simplify_asdf(w: &mut Writer, tree: Tree) -> AstResult<(Tree, bool)> {
    Ok(match simplify(w, &tree)? {
        Some(new) => (new, true),
        None => (tree, false),
    })
}

/// The transform `km` simplified, or `None` if nothing was simplified.
// C: SimplifyAsdf (:13559).
fn simplify(w: &mut Writer, km: &KeyMap) -> AstResult<Option<Tree>> {
    let Some(tag) = tag_of(km)? else {
        return Err(internal("Supplied ASDF object has no tag in SimplfyAsdf"));
    };
    if tag.contains("/concatenate") {
        simplify_concatenate(w, km)
    } else if tag.contains("/compose") {
        simplify_compose(w, km)
    } else {
        Ok(None)
    }
}

/// The `concatenate` `km` with its custom inverse and the two transforms it
/// holds each simplified, or `None` if none of them was simplified.
// C: the concatenate branch of SimplifyAsdf (:13559).
#[inline(never)]
fn simplify_concatenate(w: &mut Writer, km: &KeyMap) -> AstResult<Option<Tree>> {
    let inv = inverse_of(km);
    let simp0 = match inv {
        Some(inv) => simplify(w, inv)?,
        None => None,
    };
    let [tr0, tr1] = forward_of(km, "concatenate", "SimplfyAsdf")?;
    let simp1 = simplify(w, tr0)?;
    let simp2 = simplify(w, tr1)?;
    if simp0.is_none() && simp1.is_none() && simp2.is_none() {
        return Ok(None);
    }
    let name = name_of(km)?;
    let tr0 = simp1.unwrap_or_else(|| Box::new(tr0.clone()));
    let tr1 = simp2.unwrap_or_else(|| Box::new(tr1.clone()));
    let inv = simp0.or_else(|| inv.map(|inv| Box::new(inv.clone())));
    check_depth(1 + pair_depth(&tr0, &tr1, inv.as_deref()))?;
    let new = write_asdf_concatenate(
        w,
        Part::KeyMap(tr0),
        Part::KeyMap(tr1),
        inv.map(Part::KeyMap),
        name.as_deref(),
    )?;
    new.map(Some)
        .ok_or_else(|| internal("a concatenate could not be written in SimplifyAsdf"))
}

/// The transforms applied in series by `km`, a `compose` flattened, with its
/// custom inverse too if `ignore_inverse` is true, or `km` itself.
///
/// A `compose` inside it is flattened unless it has a custom inverse.
// C: ExpandAsdf (:2702), whose recursion is a loop here.
fn expand_asdf(km: &KeyMap, ignore_inverse: bool) -> AstResult<Vec<&KeyMap>> {
    let mut list = Vec::new();
    // The transforms still to expand, the next last.
    let mut pending = vec![(km, ignore_inverse)];
    while let Some((km, ignore_inverse)) = pending.pop() {
        let Some(tag) = tag_of(km)? else {
            return Err(internal("Supplied ASDF object has no tag in ExpandAsdf"));
        };
        if tag.contains("/compose") && (ignore_inverse || !km.map_has_key("inverse")?) {
            let [tr0, tr1] = forward_of(km, "compose", "ExpandAsdf")?;
            pending.push((tr1, false));
            pending.push((tr0, false));
        } else {
            list.push(km);
        }
    }
    Ok(list)
}

/// Whether the transform `km` is a scaling from radians to degrees (1),
/// from degrees to radians (-1), or neither (0).
///
/// A scaling is named for its direction, has no custom inverse, and is a
/// `scale` or a `concatenate` of two scalings in the same direction.
// C: AsdfConversion, whose recursion through the concatenates is a loop
// here.
fn r2d_of(km: &KeyMap) -> AstResult<i32> {
    let direction = |km: &KeyMap| -> AstResult<i32> {
        if km.map_has_key("inverse")? {
            return Ok(0);
        }
        Ok(match name_of(km)?.as_deref() {
            Some("AST__DR2D") => 1,
            Some("AST__DD2R") => -1,
            _ => 0,
        })
    };
    let r2d = direction(km)?;
    if r2d == 0 {
        return Ok(0);
    }
    let mut pending = vec![km];
    while let Some(km) = pending.pop() {
        if direction(km)? != r2d {
            return Ok(0);
        }
        let tag = tag_of(km)?.unwrap_or_default();
        if tag.contains("/concatenate-") {
            match km.entry_view("forward") {
                Some((2, tr)) if tr.len() == 2 => pending.extend(tr),
                _ => return Ok(0),
            }
        } else if !tag.contains("/scale-") {
            return Ok(0);
        }
    }
    Ok(r2d)
}

/// Shuffle the transforms of `list` down to fill the gaps left by those
/// removed.
// C: the `fillgaps` loops of SimplifyAsdf (:13559).
fn fill_gaps(list: &mut Vec<Option<Slot<'_>>>) {
    list.retain(Option::is_some);
}

/// The `compose` `km` simplified, or `None` if nothing was simplified.
// C: the compose branch of SimplifyAsdf (:13559).
#[inline(never)]
fn simplify_compose(w: &mut Writer, km: &KeyMap) -> AstResult<Option<Tree>> {
    let mut ret = false;
    let inv = inverse_of(km);
    let simp_inv = match inv {
        Some(inv) => simplify(w, inv)?,
        None => None,
    };
    ret |= simp_inv.is_some();

    let mut list: Vec<Option<Slot<'_>>> = expand_asdf(km, true)?
        .into_iter()
        .map(|km| Some(Slot::Shared(km)))
        .collect();
    let mut ndim = 0;

    // Simplify each transform in isolation, and remove the identities.
    let mut fillgaps = false;
    for slot in &mut list {
        let current = slot.take().expect("every slot is filled");
        let current = match simplify(w, current.km())? {
            Some(new) => {
                ret = true;
                Slot::Owned(new)
            }
            None => current,
        };
        let tag = tag_of(current.km())?.unwrap_or_default();
        if tag.contains("identity") && !current.km().map_has_key("inverse")? {
            if ndim == 0 {
                ndim = asdf_conversion_axes(Some(current.km()))?;
            }
            ret = true;
            fillgaps = true;
        } else {
            *slot = Some(current);
        }
    }
    if fillgaps {
        fill_gaps(&mut list);
    }

    // Cancel each scaling between radians and degrees against a scaling in
    // the opposite direction just before it.
    let mut nr2d_found = 0;
    let mut nr2d_removed = 0;
    let mut fillgaps = false;
    let mut lr2d = 0;
    for ikm in 0..list.len() {
        let current = list[ikm].as_ref().expect("every slot is filled").km();
        let mut r2d = r2d_of(current)?;
        if r2d != 0 {
            nr2d_found += 1;
        }
        if r2d != 0 && lr2d == -r2d {
            if ndim == 0 {
                ndim = asdf_conversion_axes(Some(current))?;
            }
            list[ikm - 1] = None;
            list[ikm] = None;
            ret = true;
            fillgaps = true;
            nr2d_removed += 2;
            r2d = 0;
        }
        lr2d = r2d;
    }
    if fillgaps {
        fill_gaps(&mut list);
    }

    // Merge each scaling left into the transform before it, or failing that
    // the transform after it. `merge_asdf` is told whether the scaling is
    // from radians to degrees (1) or from degrees to radians (0).
    let mut fillgaps = false;
    let mut ikm = 0;
    while ikm < list.len() && nr2d_removed < nr2d_found {
        let r2d = r2d_of(list[ikm].as_ref().expect("the current slot is filled").km())?;
        if r2d != 0 {
            let mut merged = false;
            if ikm > 0 {
                let before = list[ikm - 1].as_ref().map(Slot::km);
                if let Some(new) = merge_asdf(w, before, i32::from(r2d == 1), false)? {
                    list[ikm - 1] = Some(Slot::Owned(new));
                    list[ikm] = None;
                    ret = true;
                    fillgaps = true;
                    nr2d_removed += 1;
                    merged = true;
                }
            }
            if !merged && ikm + 1 < list.len() {
                let after = list[ikm + 1].as_ref().map(Slot::km);
                if let Some(new) = merge_asdf(w, after, i32::from(r2d == 1), true)? {
                    list[ikm] = None;
                    list[ikm + 1] = Some(Slot::Owned(new));
                    ret = true;
                    fillgaps = true;
                    nr2d_removed += 1;
                }
            }
        }
        ikm += 1;
    }
    if fillgaps {
        fill_gaps(&mut list);
    }

    if !ret {
        return Ok(None);
    }
    let name = name_of(km)?;
    let mut inv = simp_inv.or_else(|| inv.map(|inv| Box::new(inv.clone())));
    let mut list = list.into_iter().flatten();
    let Some(first) = list.next() else {
        // Every transform was an identity or cancelled another.
        if ndim <= 0 {
            return Err(internal(
                "Cannot find the number of axes of a compose that simplifies to an \
                 identity in SimplifyAsdf",
            ));
        }
        let new = write_asdf_identity(w, ndim, inv.map(Part::KeyMap), name.as_deref())?;
        return new
            .map(Some)
            .ok_or_else(|| internal("an identity could not be written in SimplifyAsdf"));
    };
    let rest: Vec<Slot<'_>> = list.collect();
    // The chain nests one level for each transform after the first, the
    // first deepest and the last, with the custom inverse, a level below
    // the top.
    let n = rest.len();
    if n > 0 || inv.is_some() {
        let mut depth = tree_depth(first.km()) + n;
        for (i, slot) in rest.iter().enumerate() {
            depth = depth.max(tree_depth(slot.km()) + n - i);
        }
        if let Some(inv) = &inv {
            depth = depth.max(tree_depth(inv) + 1);
        }
        check_depth(depth)?;
    }
    let mut new = first.into_tree();
    if n == 0 {
        // A single transform left stands for the whole compose, so it is
        // given the compose's name and custom inverse, if it has them.
        if let Some(name) = &name {
            store_0c(Some(&mut new), "name", false, name, None)?;
        }
        if let Some(inv) = inv {
            new.put_0a("inverse", AnyObject::KeyMap(inv), None)?;
        }
        return Ok(Some(new));
    }
    let nrest = rest.len();
    for (i, slot) in rest.into_iter().enumerate() {
        let last = i + 1 == nrest;
        let (inv, name) = if last {
            (inv.take().map(Part::KeyMap), name.as_deref())
        } else {
            (None, None)
        };
        new = write_asdf_compose(
            w,
            Part::KeyMap(new),
            Part::KeyMap(slot.into_tree()),
            inv,
            name,
        )?
        .ok_or_else(|| internal("a compose could not be written in SimplifyAsdf"))?;
    }
    Ok(Some(new))
}

/// The number of axes of the transform `km`: the `n_dims` of an `identity`,
/// 1 for a `scale`, and for a `concatenate` the sum of those of its two
/// transforms; 0 for any other transform, or a `concatenate` of one.
// C: AsdfConversionAxes (:13484).
fn asdf_conversion_axes(km: Option<&KeyMap>) -> AstResult<i32> {
    let Some(km) = km else { return Ok(0) };
    let Some(tag) = tag_of(km)? else {
        return Ok(0);
    };
    if tag.contains("/identity") {
        Ok(km.get_0i("n_dims")?.unwrap_or(0))
    } else if tag.contains("/scale") {
        Ok(1)
    } else if tag.contains("/concatenate") {
        match km.entry_view("forward") {
            Some((2, tr)) if tr.len() == 2 => {
                let nax0 = asdf_conversion_axes(Some(tr[0]))?;
                let nax1 = asdf_conversion_axes(Some(tr[1]))?;
                Ok(if nax0 != 0 && nax1 != 0 {
                    nax0 + nax1
                } else {
                    0
                })
            }
            _ => Ok(0),
        }
    } else {
        Ok(0)
    }
}

/// The transform `km` with a scaling between radians and degrees merged
/// into it, before it if `before` is true, else after it; `None` if there is
/// no transform or the scaling cannot be merged.
///
/// The scaling multiplies by the number of degrees in a radian if `r2d` is
/// not zero, else by the number of radians in a degree.
/// A `scale` merges it into its factor, an `affine` into its matrix, and its
/// translation if the scaling is after it, and a `concatenate` into both its
/// transforms; any of them with a custom inverse merges the opposite
/// scaling, on the other side, into the inverse, and cannot be merged if the
/// inverse cannot.
// C: MergeAsdf (:7232). A matrix or translation of an `affine` is read at
// most MXDIM rows of MXDIM values, as C reads it, and the values read are
// stored back.
fn merge_asdf(
    w: &mut Writer,
    km: Option<&KeyMap>,
    r2d: i32,
    before: bool,
) -> AstResult<Option<Tree>> {
    let Some(km) = km else { return Ok(None) };
    let Some(tag) = tag_of(km)? else {
        return Err(internal("Supplied ASDF object has no tag in MergeAsdf"));
    };
    let dval = if r2d != 0 { DR2D } else { DD2R };
    let mut ret = if tag.contains("/concatenate") {
        return merge_concatenate(w, km, r2d, before);
    } else if tag.contains("/scale") {
        let mut ret = Box::new(km.clone());
        let factor = ret.get_0d("factor")?.unwrap_or(0.0);
        ret.put_0d("factor", factor * dval, None)?;
        ret
    } else if tag.contains("/affine") {
        let mut ret = Box::new(km.clone());
        if !before && let Some(AnyObject::KeyMap(subkm)) = ret.object_mut("translation") {
            scale_values(subkm, "data", dval)?;
        }
        if let Some(AnyObject::KeyMap(subkm)) = ret.object_mut("matrix")
            && let Some(AnyObject::KeyMap(subkm2)) = subkm.object_mut("data")
        {
            for irow in 0..MXDIM {
                if !scale_values(subkm2, &format!("data_{irow}"), dval)? {
                    break;
                }
            }
        }
        ret
    } else {
        return Ok(None);
    };
    // A scale or affine with a custom inverse.
    if let Some(inv) = inverse_of(&ret) {
        match merge_asdf(w, Some(inv), i32::from(r2d == 0), !before)? {
            Some(new) => ret.put_0a("inverse", AnyObject::KeyMap(new), None)?,
            None => return Ok(None),
        }
    }
    Ok(Some(ret))
}

/// Multiply the first [`MXDIM`] values of the entry `key` of `km` by `dval`
/// and store them back in its place, if it holds numbers.
fn scale_values(km: &mut KeyMap, key: &str, dval: f64) -> AstResult<bool> {
    let Some(mut values) = km.get_1d_max(key, MXDIM)? else {
        return Ok(false);
    };
    for v in &mut values {
        *v *= dval;
    }
    km.put_1d(key, &values, None)?;
    Ok(true)
}

/// The `concatenate` `km` with a scaling merged into both its transforms,
/// as [`merge_asdf`] merges it.
// C: the concatenate branch of MergeAsdf (:7232).
#[inline(never)]
fn merge_concatenate(
    w: &mut Writer,
    km: &KeyMap,
    r2d: i32,
    before: bool,
) -> AstResult<Option<Tree>> {
    let inv = match inverse_of(km) {
        Some(inv) => match merge_asdf(w, Some(inv), i32::from(r2d == 0), !before)? {
            Some(new) => Some(new),
            None => return Ok(None),
        },
        None => None,
    };
    let [tr0, tr1] = forward_of(km, "concatenate", "MergeAsdf")?;
    let new0 = merge_asdf(w, Some(tr0), r2d, before)?;
    let new1 = merge_asdf(w, Some(tr1), r2d, before)?;
    let (Some(new0), Some(new1)) = (new0, new1) else {
        return Ok(None);
    };
    let name = name_of(km)?;
    check_depth(1 + pair_depth(&new0, &new1, inv.as_deref()))?;
    write_asdf_concatenate(
        w,
        Part::KeyMap(new0),
        Part::KeyMap(new1),
        inv.map(Part::KeyMap),
        name.as_deref(),
    )
}
