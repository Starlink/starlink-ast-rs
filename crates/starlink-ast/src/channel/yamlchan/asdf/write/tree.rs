// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The KeyMaps of the tree an ASDF write builds: the KeyMap of an ASDF
//! object, the properties every transform has, the entries that hold values
//! and the entries that hold other objects, and the tags the writers give.
//!
//! An argument or result that is an `Option<Tree>` is a KeyMap that may be
//! missing because the part of the Object it describes cannot be written:
//! storing into a missing KeyMap does nothing, and storing a missing KeyMap
//! makes the KeyMap it was stored into missing too.

// C: yamlchan.c at d1d070fb: `StartAsdfKeyMap` (:13106), `StartAsdfTransform`
// (:13182), `Store0C` (:13494), `Store1C` (:13721), `Store0D` (:13806),
// `Store0I` (:13846), `Store1D` (:13886), `Store1I` (:13931), `StoreKeyMap`
// (:14432) and `GetName` (:5099). C's NULL KeyMap is `None`.

use super::{Ahead, Inverse, Part, Tree, Writer};
use crate::channel::yamlchan::emit::{QUOTE_SUFFIX, SEQ_SUFFIX, TAG_SUFFIX, YAMLSEQ, YAMLTAG};
use crate::channel::yamlchan::tree::{ASTROPY_TAG, STSCI_TAG};
use crate::error::AstResult;
use crate::keymap::{KeyMap, SortBy};
use crate::mappings::Mapping;
use crate::serial::AnyObject;

/// The tags of the objects the writers write, each without the prefix
/// [`start_asdf_keymap`] and the string stores add.
///
/// The versions are those the C library writes, whatever the versions its
/// reader accepts.
// C: the tag strings of the writers, each given where it is used.
pub(super) mod tags {
    /// An affine transform.
    // C: `WriteAsdfAffine` (:14625).
    pub(in super::super) const AFFINE: &str = "asdf/transform/affine-1.3.0";
    /// The serial composition of two transforms.
    // C: `WriteAsdfCompose` (:14982).
    pub(in super::super) const COMPOSE: &str = "asdf/transform/compose-1.2.0";
    /// The parallel composition of two transforms.
    // C: `WriteAsdfConcatenate` (:15104).
    pub(in super::super) const CONCATENATE: &str = "asdf/transform/concatenate-1.2.0";
    /// A transform with a constant output.
    // C: `WriteAsdfConstant` (:15176).
    pub(in super::super) const CONSTANT: &str = "asdf/transform/constant-1.4.0";
    /// The quotient of the outputs of two transforms.
    // C: `WriteAsdfDivide` (:19720).
    pub(in super::super) const DIVIDE: &str = "asdf/transform/divide-1.2.0";
    /// The identity transform.
    // C: `WriteAsdfIdentity` (:15419).
    pub(in super::super) const IDENTITY: &str = "asdf/transform/identity-1.2.0";
    /// A Chebyshev polynomial.
    // C: `WriteAsdfPolynomial` (:15709).
    pub(in super::super) const ORTHO_POLYNOMIAL: &str = "asdf/transform/ortho_polynomial-1.0.0";
    /// A polynomial.
    // C: `WriteAsdfPolynomial` (:15713).
    pub(in super::super) const POLYNOMIAL: &str = "asdf/transform/polynomial-1.2.0";
    /// A permutation of axes.
    // C: `WriteAsdfRemapAxes` (:15981).
    pub(in super::super) const REMAP_AXES: &str = "asdf/transform/remap_axes-1.3.0";
    /// A rotation in three dimensions.
    // C: `WriteAsdfRotate3d` (:16052).
    pub(in super::super) const ROTATE3D: &str = "asdf/transform/rotate3d-1.2.0";
    /// A scaling.
    // C: `WriteAsdfScale` (:16122).
    pub(in super::super) const SCALE: &str = "asdf/transform/scale-1.2.0";
    /// A shift.
    // C: `WriteAsdfShift` (:16192).
    pub(in super::super) const SHIFT: &str = "asdf/transform/shift-1.2.0";
    /// An array of numbers.
    // C: `WriteAsdfNdArray` (:15487).
    pub(in super::super) const NDARRAY: &str = "asdf/core/ndarray-1.0.0";
    /// A number with a unit.
    // C: `WriteAsdfQuantity` (:15900).
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const QUANTITY: &str = "asdf/unit/quantity-1.1.0";
    /// A unit, the tag of a string.
    // C: `WriteAsdfCelestialFrame` (:14870) and `WriteAsdfFrame` (:15344).
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const UNIT: &str = "asdf/unit/unit-1.0.0";
    /// A time.
    // C: `WriteAsdfTime` (:16365).
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const TIME: &str = "asdf/time/time-1.1.0";
    /// A place on the Earth.
    // C: `WriteAsdfEarthLocation` (:15237).
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const EARTH_LOCATION: &str = "astropy/coordinates/earthlocation-1.0.0";
    /// The ICRS reference frame.
    // C: `WriteAsdfBaseFrame` (:14713-14727), for this and the next seven.
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const ICRS: &str = "astropy/coordinates/frames/icrs-1.1.0";
    /// The FK4 reference frame.
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const FK4: &str = "astropy/coordinates/frames/fk4-1.0.0";
    /// The FK4 reference frame without E-terms.
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const FK4_NOETERMS: &str = "astropy/coordinates/frames/fk4noeterms-1.0.0";
    /// The FK5 reference frame.
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const FK5: &str = "astropy/coordinates/frames/fk5-1.0.0";
    /// The galactic reference frame.
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const GALACTIC: &str = "astropy/coordinates/frames/galactic-1.0.0";
    /// The supergalactic reference frame.
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const SUPERGALACTIC: &str =
        "astropy/coordinates/frames/supergalactic-1.0.0";
    /// The ecliptic reference frame.
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const ECLIPTIC: &str =
        "astropy/coordinates/frames/barycentricmeanecliptic-1.0.0";
    /// The horizon reference frame.
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const ALTAZ: &str = "astropy/coordinates/frames/altaz-1.0.0";
    /// A celestial frame.
    // C: `WriteAsdfCelestialFrame` (:14843).
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const CELESTIAL_FRAME: &str = "gwcs/celestial_frame-1.0.0";
    /// A frame of two axes.
    // C: `WriteAsdfFrame` (:15314).
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const FRAME2D: &str = "gwcs/frame2d-1.0.0";
    /// A frame of any other number of axes.
    // C: `WriteAsdfFrame` (:15316).
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const FRAME: &str = "gwcs/frame-1.0.0";
    /// A step of a GWCS.
    // C: `WriteAsdfStep` (:16298).
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const STEP: &str = "gwcs/step-1.0.0";
    /// A GWCS.
    // C: `WriteAsdfWcs` (:16455).
    // Used by the writers of Frames.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in super::super) const WCS: &str = "gwcs/wcs-1.0.0";
    /// A FITS-WCS imaging transform.
    // C: `WriteAsdfFitswcsImaging` (:19592).
    pub(in super::super) const FITSWCS_IMAGING: &str = "gwcs/fitswcs_imaging-1.0.0";
    /// A conversion between spherical and Cartesian coordinates.
    // C: `WriteAsdfSphericalCartesian` (:19798).
    pub(in super::super) const SPHERICAL_CARTESIAN: &str = "gwcs/spherical_cartesian-1.3.0";
}

/// `tag` with the prefix it is given in full with: none if it starts with
/// `tag:`, else the astropy prefix if `astropy` is true and the tag starts
/// with `astropy`, else the STScI prefix.
fn full_tag(tag: &str, astropy: bool) -> String {
    if tag.starts_with("tag:") {
        tag.to_string()
    } else if astropy && tag.starts_with("astropy") {
        format!("{ASTROPY_TAG}{tag}")
    } else {
        format!("{STSCI_TAG}{tag}")
    }
}

/// A new KeyMap for an ASDF object tagged `tag`, if given, which is written
/// as a YAML sequence of its values if `is_seq` is true, else as a mapping.
///
/// A tag that does not start with `tag:` is given the astropy prefix if it
/// starts with `astropy`, else the STScI prefix.
// C: StartAsdfKeyMap (:13106).
pub(super) fn start_asdf_keymap(tag: Option<&str>, is_seq: bool) -> AstResult<Tree> {
    let mut km = Box::new(KeyMap::new());
    km.set_sort_by(SortBy::AgeDown);
    if let Some(tag) = tag {
        km.put_0c(YAMLTAG, &full_tag(tag, true), None)?;
    }
    if is_seq {
        km.put_0i(YAMLSEQ, 1, None)?;
    }
    Ok(km)
}

/// A new KeyMap for an ASDF transform tagged `tag`, if given, holding the
/// properties every transform has: `name`, if `name` is given, and then the
/// custom inverse `inverse`, if one is given.
///
/// The KeyMap is `None` if the inverse is a Mapping ASDF cannot hold.
// C: StartAsdfTransform (:13182).
pub(super) fn start_asdf_transform(
    w: &mut Writer,
    tag: Option<&str>,
    name: Option<&str>,
    inverse: Inverse<'_>,
) -> AstResult<Option<Tree>> {
    let ret = start_named_transform(tag, name)?;
    let km = match inverse {
        None => return Ok(Some(ret)),
        Some(Part::Mapping(map)) => w.write_mapping(map, None, None)?,
        Some(Part::KeyMap(km)) => Some(km),
        Some(Part::Written(ahead)) => Ahead::transform(ahead, w, None)?,
    };
    store_keymap(Some(ret), "inverse", km)
}

/// A new KeyMap for an ASDF transform tagged `tag`, if given, holding its
/// `name`, if given.
///
/// [`start_asdf_transform`] recurses through the writer of a Mapping for a
/// custom inverse, so this is kept out of its stack frame.
#[inline(never)]
fn start_named_transform(tag: Option<&str>, name: Option<&str>) -> AstResult<Tree> {
    let mut ret = start_asdf_keymap(tag, false)?;
    if let Some(name) = name {
        store_0c(Some(&mut *ret), "name", false, name, None)?;
    }
    Ok(ret)
}

/// The key of the entry beside `key` that says something about it.
fn aux_key(key: &str, suffix: &str) -> String {
    format!("{key}{suffix}")
}

/// Store the quote and tag entries of the string entry `key`.
// C: the second half of `Store0C` and `Store1C`, whose tag is given the
// STScI prefix whatever it starts with.
fn store_string_aux(km: &mut KeyMap, key: &str, quote: bool, tag: Option<&str>) -> AstResult<()> {
    if quote {
        km.put_0i(&aux_key(key, QUOTE_SUFFIX), 1, None)?;
    }
    if let Some(tag) = tag {
        km.put_0c(&aux_key(key, TAG_SUFFIX), &full_tag(tag, false), None)?;
    }
    Ok(())
}

/// Store the string `value` as the entry `key` of `km`, if `km` is given,
/// single-quoted if `quote` is true and tagged `tag` if a tag is given.
///
/// A tag that does not start with `tag:` is given the STScI prefix.
// C: Store0C (:13494).
pub(super) fn store_0c(
    km: Option<&mut KeyMap>,
    key: &str,
    quote: bool,
    value: &str,
    tag: Option<&str>,
) -> AstResult<()> {
    let Some(km) = km else { return Ok(()) };
    km.put_0c(key, value, None)?;
    store_string_aux(km, key, quote, tag)
}

/// Store the strings `values` as the entry `key` of `km`, if `km` is given,
/// as [`store_0c`] stores one.
// C: Store1C (:13721).
// Called by the writers of Frames.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn store_1c(
    km: Option<&mut KeyMap>,
    key: &str,
    quote: bool,
    values: &[&str],
    tag: Option<&str>,
) -> AstResult<()> {
    let Some(km) = km else { return Ok(()) };
    km.put_1c(key, values, None)?;
    store_string_aux(km, key, quote, tag)
}

/// Store the number `value` as the entry `key` of `km`, if `km` is given.
// C: Store0D (:13806).
pub(super) fn store_0d(km: Option<&mut KeyMap>, key: &str, value: f64) -> AstResult<()> {
    let Some(km) = km else { return Ok(()) };
    km.put_0d(key, value, None)
}

/// Store the integer `value` as the entry `key` of `km`, if `km` is given.
// C: Store0I (:13846).
pub(super) fn store_0i(km: Option<&mut KeyMap>, key: &str, value: i32) -> AstResult<()> {
    let Some(km) = km else { return Ok(()) };
    km.put_0i(key, value, None)
}

/// Store the numbers `values` as the entry `key` of `km`, if `km` is given.
///
/// One number is written as a scalar.
// C: Store1D (:13886).
pub(super) fn store_1d(km: Option<&mut KeyMap>, key: &str, values: &[f64]) -> AstResult<()> {
    let Some(km) = km else { return Ok(()) };
    km.put_1d(key, values, None)
}

/// Store the integers `values` as the entry `key` of `km`, if `km` is given.
///
/// One integer is written as a sequence of one element.
// C: Store1I (:13931).
pub(super) fn store_1i(km: Option<&mut KeyMap>, key: &str, values: &[i32]) -> AstResult<()> {
    let Some(km) = km else { return Ok(()) };
    km.put_1i(key, values, None)?;
    if values.len() == 1 {
        km.put_0i(&aux_key(key, SEQ_SUFFIX), 1, None)?;
    }
    Ok(())
}

/// `parent` with `child` stored as its entry `key`, or `None` if either is
/// `None`.
// C: StoreKeyMap (:14432). With `km` NULL C returns it without annulling the
// value, which the port drops.
pub(super) fn store_keymap(
    parent: Option<Tree>,
    key: &str,
    child: Option<Tree>,
) -> AstResult<Option<Tree>> {
    let (Some(mut parent), Some(child)) = (parent, child) else {
        return Ok(None);
    };
    parent.put_0a(key, AnyObject::KeyMap(child), None)?;
    Ok(Some(parent))
}

/// The `name` of the transform of `map`: `name`, if given, else `map`'s
/// Ident if the write preserves names, else its ID, if that is set.
// C: GetName (:5099), whose Mapping is never NULL.
pub(super) fn get_name<'a>(
    w: &Writer,
    name: Option<&'a str>,
    map: &'a dyn Mapping,
) -> Option<&'a str> {
    if name.is_some() {
        return name;
    }
    if w.preserve_name() {
        map.test_ident().then(|| map.ident())
    } else {
        map.test_id().then(|| map.id())
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{assert_matches, oracle_documents, writer, written};
    use super::super::{MapRef, Proxy};
    use super::*;
    use crate::error::ErrorCode;
    use crate::keymap::AstType;
    use crate::mappings::{PermMap, UnitMap, ZoomMap};

    /// The tag of the YAML node of `km`.
    fn tag_of(km: &KeyMap) -> Option<String> {
        km.get_0c(YAMLTAG).unwrap()
    }

    fn keys(km: &KeyMap) -> Vec<String> {
        (0..km.map_size()).map(|i| km.map_key(i).unwrap()).collect()
    }

    #[test]
    fn a_tag_is_given_the_prefix_it_lacks() {
        let km = start_asdf_keymap(Some(tags::SCALE), false).unwrap();
        assert_eq!(
            tag_of(&km).as_deref(),
            Some("tag:stsci.edu:asdf/transform/scale-1.2.0")
        );
        let km = start_asdf_keymap(Some(tags::ICRS), false).unwrap();
        assert_eq!(
            tag_of(&km).as_deref(),
            Some("tag:astropy.org:astropy/coordinates/frames/icrs-1.1.0")
        );
        let km = start_asdf_keymap(Some("tag:example.org:x-1.0.0"), false).unwrap();
        assert_eq!(tag_of(&km).as_deref(), Some("tag:example.org:x-1.0.0"));
        let km = start_asdf_keymap(None, true).unwrap();
        assert_eq!(keys(&km), [YAMLSEQ]);
        assert_eq!(km.get_0i(YAMLSEQ).unwrap(), Some(1));
        assert_eq!(km.sort_by(), SortBy::AgeDown);
    }

    #[test]
    fn a_string_tag_is_always_given_the_stsci_prefix() {
        let mut km = start_asdf_keymap(None, false).unwrap();
        store_0c(Some(&mut *km), "a", true, "x", Some(tags::UNIT)).unwrap();
        store_1c(Some(&mut *km), "b", false, &["y", "z"], Some("astropy/u")).unwrap();
        assert_eq!(keys(&km), ["a", "a_QUOTE", "a_TAG", "b", "b_TAG"]);
        assert_eq!(km.get_0i("a_QUOTE").unwrap(), Some(1));
        assert_eq!(
            km.get_0c("a_TAG").unwrap().as_deref(),
            Some("tag:stsci.edu:asdf/unit/unit-1.0.0")
        );
        assert_eq!(
            km.get_0c("b_TAG").unwrap().as_deref(),
            Some("tag:stsci.edu:astropy/u")
        );
    }

    #[test]
    fn one_integer_is_marked_as_a_sequence_and_one_number_is_not() {
        let mut km = start_asdf_keymap(None, false).unwrap();
        store_1i(Some(&mut *km), "one", &[3]).unwrap();
        store_1i(Some(&mut *km), "two", &[3, 4]).unwrap();
        store_1d(Some(&mut *km), "d", &[3.0]).unwrap();
        store_0d(Some(&mut *km), "s", 1.5).unwrap();
        store_0i(Some(&mut *km), "i", 2).unwrap();
        assert_eq!(keys(&km), ["one", "one_SEQ", "two", "d", "s", "i"]);
        assert_eq!(km.map_type("d").unwrap(), AstType::Double);
        assert_eq!(km.map_type("i").unwrap(), AstType::Int);
    }

    #[test]
    fn storing_into_a_missing_keymap_does_nothing() {
        store_0c(None, "a", true, "x", Some("t")).unwrap();
        store_1c(None, "a", true, &["x"], None).unwrap();
        store_0d(None, "a", 1.0).unwrap();
        store_0i(None, "a", 1).unwrap();
        store_1d(None, "a", &[1.0]).unwrap();
        store_1i(None, "a", &[1]).unwrap();
    }

    #[test]
    fn a_missing_keymap_makes_its_parent_missing() {
        let parent = start_asdf_keymap(Some(tags::SCALE), false).unwrap();
        let child = start_asdf_keymap(Some(tags::SHIFT), false).unwrap();
        let km = store_keymap(Some(parent.clone()), "c", Some(child.clone()))
            .unwrap()
            .unwrap();
        assert_eq!(keys(&km), [YAMLTAG, "c"]);
        assert!(store_keymap(Some(parent), "c", None).unwrap().is_none());
        assert!(store_keymap(None, "c", Some(child)).unwrap().is_none());
    }

    #[test]
    fn a_name_comes_from_the_id_or_the_ident() {
        let mut map = UnitMap::new(1).unwrap();
        let plain = writer(false);
        let preserving = writer(true);
        assert_eq!(get_name(&plain, None, &map), None);
        assert_eq!(get_name(&preserving, None, &map), None);
        map.set_id("the-id");
        assert_eq!(get_name(&plain, None, &map), Some("the-id"));
        assert_eq!(get_name(&preserving, None, &map), None);
        map.set_ident("");
        assert_eq!(get_name(&preserving, None, &map), Some(""));
        assert_eq!(get_name(&plain, Some("given"), &map), Some("given"));
        assert_eq!(get_name(&preserving, Some("given"), &map), Some("given"));
    }

    /// The name comes before the inverse, and both before what a writer
    /// stores after them.
    #[test]
    fn a_transform_starts_with_its_name_and_inverse() {
        let mut w = writer(false);
        let inverse = start_asdf_keymap(Some(tags::SHIFT), false).unwrap();
        let km = start_asdf_transform(
            &mut w,
            Some(tags::SCALE),
            Some("n"),
            Some(Part::KeyMap(inverse)),
        )
        .unwrap()
        .unwrap();
        assert_eq!(keys(&km), [YAMLTAG, "name", "inverse"]);
        let km = start_asdf_transform(&mut w, None, None, None)
            .unwrap()
            .unwrap();
        assert!(keys(&km).is_empty());
    }

    /// A Mapping given as the inverse is written by the writer of a Mapping,
    /// with what is known about it; one that cannot be written makes the
    /// transform missing.
    #[test]
    fn an_inverse_mapping_goes_to_the_writer_of_a_mapping() {
        let mut w = writer(false);
        let zoom = ZoomMap::new(1, 4.0).unwrap();
        let km = start_asdf_transform(
            &mut w,
            Some(tags::SCALE),
            None,
            Some(Part::Mapping(MapRef::new(&zoom))),
        )
        .unwrap()
        .unwrap();
        let inverse = super::super::super::class::map_get0a(&km, "inverse")
            .unwrap()
            .unwrap();
        assert_eq!(inverse.get_0d("factor").unwrap(), Some(4.0));

        // The test writer refuses a PermMap unless it is to have no inverse.
        let perm = PermMap::new(&[2, 1], &[2, 1], &[]).unwrap();
        let err = start_asdf_transform(
            &mut w,
            Some(tags::SCALE),
            None,
            Some(Part::Mapping(MapRef::new(&perm))),
        )
        .unwrap_err();
        assert_eq!(err.code(), ErrorCode::Inter);
        let km = start_asdf_transform(
            &mut w,
            Some(tags::SCALE),
            None,
            Some(Part::Mapping(MapRef {
                map: &perm,
                proxy: Proxy::NoInv,
            })),
        )
        .unwrap()
        .unwrap();
        assert_eq!(keys(&km), [YAMLTAG, "inverse"]);

        let mut w = super::super::Writer::new(false, |_, _, _, _| Ok(None));
        let km = start_asdf_transform(
            &mut w,
            Some(tags::SCALE),
            Some("n"),
            Some(Part::Mapping(MapRef {
                map: &zoom,
                proxy: Proxy::NotAsdf,
            })),
        )
        .unwrap();
        assert!(km.is_none());
    }

    /// Every tag of the table is written as the oracle shows it.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn every_tag_is_in_the_oracle() {
        let all = [
            tags::AFFINE,
            tags::COMPOSE,
            tags::CONCATENATE,
            tags::CONSTANT,
            tags::DIVIDE,
            tags::IDENTITY,
            tags::ORTHO_POLYNOMIAL,
            tags::POLYNOMIAL,
            tags::REMAP_AXES,
            tags::ROTATE3D,
            tags::SCALE,
            tags::SHIFT,
            tags::NDARRAY,
            tags::QUANTITY,
            tags::UNIT,
            tags::TIME,
            tags::EARTH_LOCATION,
            tags::ICRS,
            tags::FK4,
            tags::FK4_NOETERMS,
            tags::FK5,
            tags::GALACTIC,
            tags::SUPERGALACTIC,
            tags::ECLIPTIC,
            tags::ALTAZ,
            tags::CELESTIAL_FRAME,
            tags::FRAME2D,
            tags::FRAME,
            tags::STEP,
            tags::WCS,
            tags::FITSWCS_IMAGING,
            tags::SPHERICAL_CARTESIAN,
        ];
        let docs = oracle_documents().join("\n");
        for tag in all {
            let full = full_tag(tag, true);
            let text = match full.strip_prefix("tag:stsci.edu:asdf/") {
                Some(short) => format!("!{short}"),
                None => format!("!<{full}>"),
            };
            // A tag is followed by the end of its line or a space.
            assert!(
                docs.contains(&format!("{text}\n")) || docs.contains(&format!("{text} ")),
                "{text} is in no oracle document"
            );
        }
    }

    /// `zoommap-1`: a transform with no name or inverse is its tag and its
    /// own properties.
    #[test]
    #[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
    fn a_bare_transform_matches_the_oracle() {
        let mut w = writer(false);
        let mut km = start_asdf_transform(&mut w, Some(tags::SCALE), None, None)
            .unwrap()
            .unwrap();
        store_0d(Some(&mut *km), "factor", 2.5).unwrap();
        assert_matches("zoommap-1", &written("transform", &km));
    }
}
