// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The KeyMap of associated data that any Object may carry.
//!
//! An Object can hold a KeyMap of data the library keeps with it for its own
//! use, such as the summary of the ASDF transform a Mapping was read from,
//! which a YamlChan reader stores so that the transform can be written back
//! in the same form.
//! It is not an attribute and has no public accessor.
//!
//! The KeyMap is created when it is first asked for, so an Object that never
//! uses it holds no allocation, only the one pointer-sized [`AssocKeyMap`].
//! A Native dump writes it, as the item `KeyMap` of the Object part, only
//! when it holds at least one entry, and a load reads it back; so an empty
//! KeyMap is lost by a dump and a load, as it is in C.
//!
//! How C's reference-counted convention maps onto owned values:
//!
//! - The KeyMap belongs to the Object, and C hands out new references to the
//!   same KeyMap each time it is asked for; here the Object lends it
//!   ([`AssocKeyMap::get`], [`AssocKeyMap::get_or_create`]).
//! - A copy of the Object takes a deep copy of the KeyMap, as C's `astCopy`
//!   does, so `Clone` of the Object clones it.
//! - Where C keeps an Object it was given, sharing it, such as a
//!   simplification that changes nothing, the port keeps the Object it owns
//!   or a clone of it, and with it the KeyMap.
//!   Where C makes a new Object, such as a simplification that merges a
//!   Mapping with another or a split that picks a Mapping out of a compound
//!   one, the new Object has none.
//! - Inverting a Mapping changes the Mapping in place and keeps it.
//! - Object equality does not look at it, as C's `astEqual` does not, so
//!   [`AssocKeyMap`] compares equal to any other.
//! - A KeyMap C stores an Object in holds a reference to that Object, shared
//!   with whoever else holds it, and here holds a copy of it: the stored
//!   Objects are never changed through the KeyMap, so the two cannot be told
//!   apart.
//!
//! Where it lives: on the Mapping flags of every class that is a Mapping
//! (Mappings, FrameSets, CmpFrames, Regions and Plots), with the Frame
//! attributes of the Frame classes that are not, and on KeyMaps (and so
//! Tables and FitsTables), Channels and FitsChans.
//! A Frame's Axis and a Region's PointSet, Objects in C, are parts of the
//! Object that holds them here and carry none: a dump's KeyMap on either is
//! not read, and none is written.

// C: object.c (`keymap` in the AstObject structure, `astGetKeyMap`,
// `astHasKeyMap`, and the copy, delete, dump and load of it).

use crate::error::AstResult;
use crate::keymap::KeyMap;
use crate::serial::{Node, Serializable};

/// The KeyMap of associated data an Object may carry, absent until it is
/// first asked for.
#[derive(Debug, Clone, Default)]
pub(crate) struct AssocKeyMap(Option<Box<KeyMap>>);

impl PartialEq for AssocKeyMap {
    /// Always true: Object equality does not look at the associated KeyMap.
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl AssocKeyMap {
    /// The associated KeyMap read from a dump, if the dump held one.
    pub(crate) fn loaded(km: Option<KeyMap>) -> Self {
        AssocKeyMap(km.map(Box::new))
    }

    /// Whether the Object has an associated KeyMap, empty or not.
    // C: astHasKeyMap.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn has(&self) -> bool {
        self.0.is_some()
    }

    /// The associated KeyMap, if the Object has one.
    pub(crate) fn get(&self) -> Option<&KeyMap> {
        self.0.as_deref()
    }

    /// The associated KeyMap, created empty if the Object has none.
    // C: astGetKeyMap.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn get_or_create(&mut self) -> &mut KeyMap {
        self.0.get_or_insert_with(Box::default)
    }

    /// Write the associated KeyMap as the `KeyMap` item of the Object part
    /// of a dump, if it holds at least one entry.
    // C: object.c Dump, after Nobj.
    pub(crate) fn write(&self, node: &mut Node) -> AstResult<()> {
        if let Some(km) = self.get().filter(|km| km.map_size() > 0) {
            node.push_object(
                "KeyMap",
                km.to_node()?,
                "KeyMap of associated data".to_string(),
            );
        }
        Ok(())
    }
}

/// An Object that can carry an associated KeyMap.
pub(crate) trait HasAssocKeyMap {
    /// The Object's associated KeyMap, to change.
    fn assoc_keymap_mut(&mut self) -> &mut AssocKeyMap;
}

impl<T: crate::mappings::Mapping + ?Sized> HasAssocKeyMap for T {
    fn assoc_keymap_mut(&mut self) -> &mut AssocKeyMap {
        &mut self.mapping_flags_mut().assoc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn created_on_first_request_and_kept() {
        let mut assoc = AssocKeyMap::default();
        assert!(!assoc.has());
        assert!(assoc.get().is_none());
        assoc.get_or_create().put_0i("answer", 42, None).unwrap();
        assert!(assoc.has());
        assert_eq!(assoc.get_or_create().get_0i("answer").unwrap(), Some(42));
    }

    #[test]
    fn a_clone_is_a_deep_copy() {
        let mut assoc = AssocKeyMap::default();
        assoc.get_or_create().put_0i("answer", 42, None).unwrap();
        let mut copy = assoc.clone();
        copy.get_or_create().put_0i("answer", 7, None).unwrap();
        assert_eq!(assoc.get().unwrap().get_0i("answer").unwrap(), Some(42));
    }

    #[test]
    fn an_empty_keymap_is_not_written() {
        let mut assoc = AssocKeyMap::default();
        assoc.get_or_create();
        let mut node = Node::new("Frame");
        assoc.write(&mut node).unwrap();
        assert!(node.get_object("KeyMap").is_none());
    }

    #[test]
    fn it_costs_one_pointer() {
        assert_eq!(
            std::mem::size_of::<AssocKeyMap>(),
            std::mem::size_of::<usize>()
        );
    }
}
