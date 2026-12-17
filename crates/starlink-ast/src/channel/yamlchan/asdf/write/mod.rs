// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The writers of the ASDF encoding of a [`YamlChan`](super::super::YamlChan):
//! each describes part of an Object as a tree of KeyMaps, which the emission
//! layer then writes as an ASDF document.
//!
//! Each writer returns `Ok(None)` for what ASDF cannot hold, and a KeyMap
//! that would hold such a part is itself `None`, so an Object with any part
//! ASDF cannot hold writes nothing.
//! The KeyMaps of the tree follow the conventions of the emission layer: the
//! tag of each in its `YAMLTAG` entry, and the entries in the order they
//! were stored.
//!
//! # Owned values
//!
//! A write takes the Object it writes by shared reference and changes nothing
//! in it, neither while it writes nor after.
//! What the writers need to know about a Mapping beyond the Mapping itself
//! travels beside it, as a [`Proxy`] in a [`MapRef`]:
//!
//! - [`Proxy::NoInv`] says that the Mapping is written as the inverse of
//!   another transform, or as an operand of a `divide`, and so is given no
//!   inverse of its own.
//!   A writer that would otherwise derive an inverse from the Mapping (a
//!   PermMap or a PolyMap) derives none.
//!   A CmpMap does not pass it on to the Mappings it holds.
//! - [`Proxy::NotAsdf`] says that the Mapping is a CmpMap already found not
//!   to match a pattern of Mappings that one ASDF transform describes, so the
//!   match is not tried again.
//!   A CmpMap whose match fails passes it to each component whose Mappings
//!   were in the list searched: a CmpMap combining its two in the same way
//!   (in series or in parallel), and which may be simplified, and through
//!   such components to the components of theirs that were.
//!   Any other component, and what a Mapping of any other class holds, is
//!   passed [`Proxy::Unset`], and is matched when it is written.
//!   After a successful match the chain of transforms of the Mappings the
//!   CmpMap applies is written directly, with no CmpMap to carry it, and
//!   each Mapping it joins is written as [`Proxy::Unset`].
//!   A CmpMap that is wholly one sequence whose transform cannot be written
//!   passes [`Proxy::Unset`] to its components, which are matched in turn.
//! - [`Proxy::Unset`] is every other Mapping.
//!
//! A Mapping to be written with a different Invert from its own, as a
//! component of a compound Mapping or as an inverse, is written as a clone
//! with that Invert, made only when the two differ; the clone goes with the
//! [`Proxy`] the Mapping would have had.
//!
//! The KeyMaps of the tree are owned by their parents.
//! A KeyMap is given to a writer by value ([`Part::KeyMap`]) and moved into
//! the tree; one that is to go to two places is cloned.
//!
//! Because the state travels with each call, two writes of the same Object
//! give the same document.
//!
//! [`Writer`] holds what is fixed for the whole write: the channel's
//! PreserveName, and the writer of a Mapping, which the writers of transforms
//! that hold other transforms call back into; and how deeply those calls
//! nest.
//!
//! # Limits
//!
//! The writers recurse through the writer of a Mapping once for each
//! Mapping they write inside another, so a write refuses, with
//! [`ErrorCode::Yaml`], a Mapping nested more deeply than
//! [`MAX_YAML_WRITE_NESTING`] and a Mapping whose calls of the writer of a
//! Mapping would nest more deeply, before anything is written.
//! A level is a call of [`Writer::write_mapping`], or a level of the
//! `concatenate`s a Mapping of many axes or a PermMap of many runs is
//! written as, which are built in loops and counted with
//! [`Writer::check_nesting`]; a TranMap's forward Mapping, whose transform
//! is the TranMap's, is written at the TranMap's level
//! ([`Writer::write_mapping_at_same_level`]).
//!
//! The KeyMaps of the tree can nest more deeply than the levels counted: a
//! leaf writer nests some transforms inside others without a call of the
//! writer of a Mapping (a PolyMap of two outputs is a `concatenate` of two
//! `polynomial`s, a WcsMap of three or more axes wraps its projection in a
//! `compose` and a `concatenate`), and an `ndarray` is a level below the
//! transform that holds it. Those are a few levels below a counted level,
//! never a chain of them, and the emission layer, which recurses through
//! each KeyMap level after the tree is built, needs about 2 KiB of stack for
//! each transform it holds in an unoptimized build, less than a counted
//! level of the writers.
//!
//! The KeyMaps of the tree are boxed ([`Tree`]), and the work of each
//! recursive writer that does not recurse is kept in functions of its own,
//! so that a level costs little stack.
//! The deepest Mapping of each shape the limit admits is written within
//! 512 KiB of stack, half of a 1 MiB thread stack, in an unoptimized build
//! on macOS aarch64 (the tests run them there): the writers need about
//! 3.3 KiB a level for a CmpMap, 434 KiB for the deepest chain of CmpMaps
//! and 449 KiB for the deepest ending in a Mapping written with levels below
//! its own, and the emission layer about 2 KiB a level for the rest, a
//! TranMap whose inverse Mapping is the next TranMap, the chain a CmpMap
//! holding a sequence written as one transform is written as, and the
//! levels built in loops among them.
//!
//! A CmpMap holding such a sequence among other Mappings is written as the
//! chain of `compose`s or `concatenate`s of the Mappings it applies that C
//! builds as new CmpMaps and writes, built here in a loop, the levels of the
//! chain counted as C's recursion through it counts them
//! ([`Writer::write_mapping_below`]).
//!
//! The Mapping of each step of a FrameSet is written under the same limit,
//! a level below the step, two below the `wcs`.
//! The simplification of a step's transform recurses through the
//! `concatenate`s and the `compose`s with custom inverses it holds, which
//! nest no more deeply than the tree the writers built, and joins the
//! transforms of a flattened `compose` in a loop; a chain it would join more
//! deeply than [`MAX_YAML_WRITE_STEP_DEPTH`] is refused before it is made.
//! The deepest Mapping of each shape above, as the Mapping of a step, is
//! written within 512 KiB too: 450 KiB for the deepest chain of CmpMaps,
//! 466 KiB for the deepest ending in a PolyMap with an inverse, and 306 KiB
//! for a step whose simplified transform nests as deeply as
//! [`MAX_YAML_WRITE_STEP_DEPTH`] allows.
//! A FrameSet of many Frames is written in loops, a step at a time, and a
//! Frame of many axes in a loop over its axes; a CmpFrame nested many deep
//! on the path is copied by the writer as a clone copies it, with no more
//! stack.

// C: yamlchan.c at 37b056e8. `write_mapping_document` and
// `write_frame_document` are the ASDF branch of `Write` (:2392-2424). The
// writers of Frames and FrameSets are in `frames.rs`, `SimplifyAsdf` in
// `simplify.rs`. The writer of a Mapping and the writers of its
// classes are in `mappings.rs`, the matching of patterns in `patterns.rs`.
// The tree builders are in `tree.rs`
// (`StartAsdfKeyMap` :13983, `StartAsdfTransform` :14059, `Store0C` :14371,
// `Store1C` :14685, `Store0D` :14772, `Store0I` :14812, `Store1D` :14852,
// `Store1I` :14899, `StoreKeyMap` :15440, `GetName` :5577), the `WriteAsdf*`
// leaf writers and `WcsMapAsdfClass` (:18982) in `leaf.rs`.
//
// C's writer changes the Objects it writes, and this is how each change maps
// onto the owned values above.
//
// - Temporary Invert. `WriteCmpMap` (:17561) and `WriteTranMap` (:18740) set
//   each component's Invert to the value `astDecompose` gives and restore it
//   afterwards; `IsAsdfTransform` (:6438) and the finders do the same around
//   `astCmpMap`; `WritePermMap` (:17984) and `WritePolyMap` (:18227) invert
//   an `astCopy`. In the port the first three become a clone with that Invert
//   (the components are borrowed, so they cannot be set), and the copies stay
//   copies.
// - Proxy NOINV (:680). `WritePermMap` and `WritePolyMap` set it on the
//   inverted copy they pass as `mapinv`, and `WriteAsdfDivide` (:20689) sets
//   it on each operand that has no Proxy, around its `WriteMapping`, and
//   clears it after. Only `WritePermMap` and `WritePolyMap` read it, as "any
//   Proxy" (`!astGetProxy( map )`), on the Mapping they are given; it has no
//   effect on a CmpMap. In the port it is `Proxy::NoInv` on the `MapRef` of
//   that copy or operand.
// - Proxy NOTASDF (:665). `IsAsdfTransform` returns at once for a CmpMap
//   holding it for its current Invert (NOTASDF or NOTASDF_INV). After a
//   failed match `SetNotAsdf` (:13157) sets it on the CmpMap for its Invert
//   and, through `astDecompose` with the CmpMap set to that Invert, on each
//   CmpMap component that `astMapList` expanded into the list searched
//   (`Expanded`), for the Invert the CmpMap gives it, which `WriteCmpMap`
//   sets before writing it, and so on down; it does not descend into a
//   component searched only as a whole, nor through a Mapping of another
//   class (a TranMap holding a CmpMap). After a successful match
//   `IsAsdfTransform` sets it on each new CmpMap of the chain it builds,
//   whose other Mappings are those of the flattened list and keep their own
//   Proxy, which within one write is none, as a CmpMap is matched before any
//   CmpMap inside it is written. The port writes the chain without building
//   it, and writes each Mapping of the list with no Proxy. An Object the port
//   writes shares no part with another, so within one write C reaches a
//   stamped CmpMap only through the CmpMap that stamped it, and passing
//   `Proxy::NotAsdf` down with each component gives the same result with no
//   Object to hold it. (A C caller can build a CmpMap holding one Mapping
//   twice; C then skips the match for the second.) A Mapping the port
//   writes has no Proxy before the write starts, as in C unless a caller of
//   C (such as pyast) has set one.
// - C's NOTASDF lasts after the write, and a later write of the same Object
//   in the same direction skips the match, which, the mark being set only on
//   CmpMaps whose list was searched in that direction, would fail again: the
//   lasting mark changes no document. The oracle cases
//   `notasdf-affine-after-inverted-write`, a CmpMap written inverted and
//   then forward, and `notasdf-component-affine`,
//   `notasdf-component-affine-reset` and `notasdf-component-after-write`, an
//   affine in a parallel CmpMap inside a series one, from a Native dump and
//   alone after the series one was written, give the same document in C and
//   in the port.
// - `WriteAsdfDivide` clears the NOINV it set, which also removes a NOTASDF
//   that `SetNotAsdf` set on the operand in between; it changes no
//   document either.
// - KeyMaps. C shares a KeyMap between the places it is put (`astMapPut0A`
//   and `astMapPut1A` clone the pointer) and changes some in place
//   (`MergeAsdf`, :7232). The port's tree owns each KeyMap, so a KeyMap C
//   puts in two places is cloned, and a writer that changes a KeyMap in
//   place must change every copy C would have shared.

mod frames;
mod leaf;
mod mappings;
mod patterns;
mod simplify;
mod tree;

use super::Size;
use crate::channel::base::ChannelBase;
use crate::channel::yamlchan::emit::write_values;
use crate::constants::MAX_YAML_WRITE_NESTING;
#[cfg(doc)]
use crate::constants::MAX_YAML_WRITE_STEP_DEPTH;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::Frame;
use crate::keymap::KeyMap;
use crate::mappings::{DynMapping, Mapping};
use std::rc::Rc;

/// What the writers know about a Mapping that is not part of the Mapping.
// C: the value of the Object's Proxy attribute as the writer sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Proxy {
    /// Nothing is known.
    Unset,
    /// The Mapping is written with no inverse of its own.
    // C: NOINV.
    NoInv,
    /// The Mapping is a CmpMap that matches no pattern of an ASDF transform.
    // C: NOTASDF.
    NotAsdf,
}

/// A Mapping to write, with what the writers know about it.
#[derive(Clone, Copy)]
pub(crate) struct MapRef<'a> {
    /// The Mapping.
    pub(crate) map: &'a dyn Mapping,
    /// What the writers know about it.
    pub(crate) proxy: Proxy,
}

impl<'a> MapRef<'a> {
    /// `map`, of which nothing is known.
    pub(crate) fn new(map: &'a dyn Mapping) -> Self {
        MapRef {
            map,
            proxy: Proxy::Unset,
        }
    }
}

/// The KeyMap of an ASDF object of the tree, boxed.
///
/// The writers recurse once for each transform written inside another, and
/// pass these KeyMaps up through each level; boxed, each is a pointer in
/// their stack frames rather than the KeyMap itself.
pub(crate) type Tree = Box<KeyMap>;

/// A transform given to a writer: a Mapping to write, or a KeyMap that
/// already describes it.
// C: an `AstObject *` that is either a Mapping or a KeyMap.
pub(crate) enum Part<'a> {
    /// A Mapping, written by the writer of a Mapping.
    Mapping(MapRef<'a>),
    /// The KeyMap of a transform already written.
    KeyMap(Tree),
    /// A custom inverse written before the writer it is given to needs it.
    Written(Rc<Ahead<'a>>),
}

/// A Mapping written as a custom inverse before the writer it is given to
/// needs it, and what writing it gave: its KeyMap, `None` if ASDF cannot
/// hold it, or the error that writing it gave, which that writer gives when
/// it comes to write the inverse.
///
/// It was written with no name, as a custom inverse is; given a name, it is
/// written again with that name, as it would have been had it not been
/// written ahead.
pub(crate) struct Ahead<'a> {
    /// The Mapping, with the Invert it is written with: borrowed, or a copy
    /// if its Invert is not the one it is written with.
    map: Result<&'a dyn Mapping, DynMapping>,
    /// What the writer of a Mapping gave for it, with no name.
    result: AstResult<Option<Tree>>,
}

impl<'a> Ahead<'a> {
    /// `map`, of which nothing is known, written now as a custom inverse.
    pub(crate) fn write(w: &mut Writer, map: Result<&'a dyn Mapping, DynMapping>) -> Rc<Self> {
        let result = {
            let held = match &map {
                Ok(map) => *map,
                Err(map) => map.as_ref(),
            };
            w.write_mapping(MapRef::new(held), None, None)
        };
        Rc::new(Ahead { map, result })
    }

    /// The transform of the Mapping, named `name` if a name is given.
    pub(crate) fn transform(
        ahead: Rc<Self>,
        w: &mut Writer,
        name: Option<&str>,
    ) -> AstResult<Option<Tree>> {
        if name.is_some() {
            let held = match &ahead.map {
                Ok(map) => *map,
                Err(map) => map.as_ref(),
            };
            return w.write_mapping(MapRef::new(held), None, name);
        }
        match Rc::try_unwrap(ahead) {
            Ok(ahead) => ahead.result,
            Err(shared) => shared.result.clone(),
        }
    }
}

/// The custom inverse of a transform: none, a Mapping whose forward
/// transformation is the inverse, or the KeyMap of the transform that is.
// C: the `mapinv` argument of the writers, NULL or a Mapping or a KeyMap.
pub(crate) type Inverse<'a> = Option<Part<'a>>;

/// The writer of a Mapping: the KeyMap of the ASDF transform of a Mapping,
/// with a custom inverse and a name if given, or `None` if ASDF cannot hold
/// it.
// C: the signature of `WriteMapping` (:17785).
pub(crate) type WriteMappingFn =
    fn(&mut Writer, MapRef<'_>, Inverse<'_>, Option<&str>) -> AstResult<Option<Tree>>;

/// The state of the writers through one write.
// C: the YamlChan whose write calls the writers; of its attributes they use
// only PreserveName.
pub(crate) struct Writer {
    /// Whether a Mapping's Ident gives the `name` of its transform, rather
    /// than its ID.
    preserve_name: bool,
    /// The writer of a Mapping.
    write_mapping: WriteMappingFn,
    /// How many calls of the writer of a Mapping are under way, each inside
    /// the last.
    depth: usize,
}

impl Writer {
    /// The state at the start of a write, with `preserve_name` the
    /// PreserveName of the YamlChan and `write_mapping` the writer of a
    /// Mapping.
    pub(crate) fn new(preserve_name: bool, write_mapping: WriteMappingFn) -> Self {
        Writer {
            preserve_name,
            write_mapping,
            depth: 0,
        }
    }

    /// Whether a Mapping's Ident gives the `name` of its transform, rather
    /// than its ID.
    pub(crate) fn preserve_name(&self) -> bool {
        self.preserve_name
    }

    /// The KeyMap of the ASDF transform of `map`, with the custom inverse
    /// `mapinv` and the name `name` if given, or `None` if ASDF cannot hold
    /// it.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Yaml`] if the calls of the writer of a Mapping would
    /// nest more deeply than [`MAX_YAML_WRITE_NESTING`].
    pub(crate) fn write_mapping(
        &mut self,
        map: MapRef<'_>,
        mapinv: Inverse<'_>,
        name: Option<&str>,
    ) -> AstResult<Option<Tree>> {
        self.check_nesting(1)?;
        self.depth += 1;
        let ret = (self.write_mapping)(self, map, mapinv, name);
        self.depth -= 1;
        ret
    }

    /// The KeyMap of the ASDF transform of `map`, as
    /// [`write_mapping`](Self::write_mapping) gives it, for a Mapping whose
    /// transform is that of the Mapping being written, at the same level.
    ///
    /// The call is not counted towards [`MAX_YAML_WRITE_NESTING`]; the
    /// nesting of Mappings that are written so is bounded by the check of
    /// the whole Mapping before its write.
    pub(crate) fn write_mapping_at_same_level(
        &mut self,
        map: MapRef<'_>,
        mapinv: Inverse<'_>,
        name: Option<&str>,
    ) -> AstResult<Option<Tree>> {
        (self.write_mapping)(self, map, mapinv, name)
    }

    /// The KeyMap of the ASDF transform of `map`, as
    /// [`write_mapping`](Self::write_mapping) gives it, for a Mapping held
    /// `levels` levels below the Mapping being written by transforms built
    /// without a call of the writer of a Mapping for each: counted as that
    /// many calls more.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Yaml`] if the calls would nest more deeply than
    /// [`MAX_YAML_WRITE_NESTING`].
    pub(crate) fn write_mapping_below(
        &mut self,
        levels: usize,
        map: MapRef<'_>,
        mapinv: Inverse<'_>,
        name: Option<&str>,
    ) -> AstResult<Option<Tree>> {
        self.check_nesting(levels.saturating_add(1))?;
        self.depth += levels;
        let ret = self.write_mapping(map, mapinv, name);
        self.depth -= levels;
        ret
    }

    /// Check that `levels` more levels of transforms, inside those the calls
    /// of the writer of a Mapping under way are writing, are within
    /// [`MAX_YAML_WRITE_NESTING`].
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Yaml`] if they are not.
    // Port-only limit: C's writers recurse without bound.
    pub(crate) fn check_nesting(&self, levels: usize) -> AstResult<()> {
        if self.depth.saturating_add(levels) > MAX_YAML_WRITE_NESTING {
            return Err(nesting_error());
        }
        Ok(())
    }
}

/// The error of a write nested more deeply than the writers allow.
fn nesting_error() -> AstError {
    AstError::new(
        ErrorCode::Yaml,
        format!(
            "astWrite(YamlChan): Transforms nested more than {MAX_YAML_WRITE_NESTING} deep \
             cannot be written."
        ),
    )
}

/// Write the Mapping `map` as an ASDF document whose root key is
/// `transform`, through the channel `base` at the indentation `indent`, the
/// `name` of each transform being the Ident of its Mapping if
/// `preserve_name` is true, else its ID.
///
/// Gives 1 if the document was written, and 0, with nothing written, if
/// ASDF cannot hold the Mapping.
///
/// # Errors
///
/// - [`ErrorCode::Yaml`] for a Mapping nested beyond the
///   [limits](self#limits).
/// - The errors of the writers and of the emission layer.
// C: the ASDF branch of `Write` (:2392-2424) for a Mapping that is not a
// Frame.
pub(in crate::channel::yamlchan) fn write_mapping_document(
    base: &mut ChannelBase,
    indent: i32,
    preserve_name: bool,
    map: &dyn Mapping,
) -> AstResult<usize> {
    // Port-only limit: C writes a Mapping however deeply it nests.
    if Size::of(map).depth > MAX_YAML_WRITE_NESTING {
        return Err(nesting_error());
    }
    let mut w = Writer::new(preserve_name, mappings::write_mapping);
    let Some(tree) = w.write_mapping(MapRef::new(map), None, None)? else {
        return Ok(0);
    };
    write_values(base, indent, "transform", &tree)?;
    Ok(1)
}

/// Write the Frame `frame` as an ASDF document, through the channel `base`
/// at the indentation `indent`, the `name` of each transform being the
/// Ident of its Mapping if `preserve_name` is true, else its ID: a FrameSet
/// as a GWCS `wcs` under the root key `wcs`, and any other Frame as a GWCS
/// frame under the root key `frame`.
///
/// Gives 1 if the document was written, and 0, with nothing written, if
/// ASDF cannot hold the Frame.
///
/// # Errors
///
/// - [`ErrorCode::Yaml`] for a Mapping of a FrameSet beyond the
///   [limits](self#limits).
/// - The errors of the writers and of the emission layer.
// C: the ASDF branch of `Write` (:2392-2424) for a FrameSet and a Frame.
pub(in crate::channel::yamlchan) fn write_frame_document(
    base: &mut ChannelBase,
    indent: i32,
    preserve_name: bool,
    frame: &dyn Frame,
) -> AstResult<usize> {
    let mut w = Writer::new(preserve_name, mappings::write_mapping);
    let (key, tree) = match frame.as_frameset() {
        Some(fs) => ("wcs", frames::write_frameset(&mut w, fs)?),
        None => ("frame", frames::write_frame(frame)?),
    };
    let Some(tree) = tree else {
        return Ok(0);
    };
    write_values(base, indent, key, &tree)?;
    Ok(1)
}

/// The error of storing into, or annulling, a KeyMap that is not there.
// C: `astIsAObject` (object.c :5565) for a NULL pointer; C reaches it by
// passing a KeyMap that a writer has annulled. `0x0` is how macOS prints a
// NULL `%p`; glibc prints `(nil)`, so on Linux C's text differs.
pub(crate) fn null_object_error() -> AstError {
    AstError::new(
        ErrorCode::Objin,
        "astIsAObject(<NULL>): Invalid Object pointer given (points at address 0x0).",
    )
}

#[cfg(test)]
pub(super) mod test_support {
    use std::path::PathBuf;

    use super::{Inverse, MapRef, Tree, Writer};
    use crate::channel::base::ChannelBase;
    use crate::channel::yamlchan::emit::write_values;
    use crate::channel::{Channel, NativeChannel};
    use crate::error::{AstError, AstResult, ErrorCode};
    use crate::keymap::KeyMap;
    use crate::mappings::Mapping;
    use crate::serial::AnyObject;

    /// The directory of the write oracle.
    fn oracle_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/yamlchan_write_oracle")
    }

    /// The document C wrote for the oracle case `name`.
    pub(in crate::channel::yamlchan) fn oracle(name: &str) -> String {
        let path = oracle_dir().join(format!("{name}.asdf"));
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
    }

    /// Every document of the oracle.
    pub(in crate::channel::yamlchan) fn oracle_documents() -> Vec<String> {
        let mut docs = Vec::new();
        for entry in std::fs::read_dir(oracle_dir()).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "asdf") {
                docs.push(std::fs::read_to_string(&path).unwrap());
            }
        }
        docs
    }

    /// The Object of the oracle case `name`, read from its Native input.
    pub(in crate::channel::yamlchan) fn input(name: &str) -> AnyObject {
        let path = oracle_dir().join(format!("inputs/{name}.native"));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        NativeChannel::from_string(&text)
            .read()
            .unwrap()
            .unwrap_or_else(|| panic!("{name}: no Object"))
    }

    /// The document `write_values` writes for `tree` under the root key
    /// `key`, at Indent 2.
    pub(in crate::channel::yamlchan) fn written(key: &str, tree: &KeyMap) -> String {
        let mut base = ChannelBase::with_string_sink();
        write_values(&mut base, 2, key, tree).unwrap();
        base.into_string()
    }

    /// Compare `text` with the document of the oracle case `name`, byte for
    /// byte.
    pub(in crate::channel::yamlchan) fn assert_matches(name: &str, text: &str) {
        let expected = oracle(name);
        assert_same(name, text, &expected);
    }

    /// Compare `text` with `expected`, byte for byte.
    pub(in crate::channel::yamlchan) fn assert_same(name: &str, text: &str, expected: &str) {
        if text != expected {
            let line = text
                .lines()
                .zip(expected.lines())
                .position(|(a, b)| a != b)
                .map_or(String::from("(a length)"), |i| format!("line {}", i + 1));
            panic!("{name}: differs at {line}\n--- port\n{text}\n--- C\n{expected}");
        }
    }

    /// The lines of the entry `key` of the oracle case `name`, from its
    /// `key:` line to the last line indented more deeply, with the
    /// indentation of the `key:` line removed: the text that writing that
    /// entry alone at the root, under the same key, puts between the
    /// document's start and end lines.
    pub(in crate::channel::yamlchan) fn oracle_fragment(name: &str, key: &str) -> String {
        let doc = oracle(name);
        let lines: Vec<&str> = doc.lines().collect();
        let start = lines
            .iter()
            .position(|l| {
                let t = l.trim_start();
                t.starts_with(&format!("{key}:")) || t.starts_with(&format!("- {key}:"))
            })
            .unwrap_or_else(|| panic!("{name}: no entry '{key}'"));
        let indent = lines[start].find(key).unwrap();
        let mut fragment = vec![&lines[start][indent..]];
        for line in &lines[start + 1..] {
            let depth = line.len() - line.trim_start().len();
            if depth <= indent {
                break;
            }
            fragment.push(&line[indent..]);
        }
        fragment.join("\n") + "\n"
    }

    /// The body of a document `written` wrote: the lines between the
    /// `--- !core/asdf-1.1.0` line and the `...` line.
    pub(in crate::channel::yamlchan) fn body(text: &str) -> String {
        let lines: Vec<&str> = text.lines().collect();
        let start = lines.iter().position(|l| l.starts_with("---")).unwrap() + 1;
        let end = lines.iter().rposition(|l| *l == "...").unwrap();
        lines[start..end].join("\n") + "\n"
    }

    /// A writer of a Mapping for tests, which writes only the Mappings the
    /// tests give it.
    ///
    /// A ZoomMap of one axis is a `scale`, and a PermMap given
    /// [`Proxy::NoInv`](super::Proxy::NoInv) a `remap_axes` of its
    /// permutation; anything else is an error.
    pub(in crate::channel::yamlchan) fn write_mapping(
        w: &mut Writer,
        map: MapRef<'_>,
        mapinv: Inverse<'_>,
        name: Option<&str>,
    ) -> AstResult<Option<Tree>> {
        use super::Proxy;
        use super::leaf::{write_asdf_remap_axes, write_asdf_scale};
        use super::tree::get_name;
        use crate::mappings::{PermMap, ZoomMap};
        let name = get_name(w, name, map.map);
        let any = map.map.as_any();
        if let Some(zoom) = any.downcast_ref::<ZoomMap>()
            && zoom.nin() == 1
        {
            return write_asdf_scale(w, zoom.zoom(), mapinv, name);
        }
        if let Some(perm) = any.downcast_ref::<PermMap>()
            && map.proxy == Proxy::NoInv
        {
            // The permutation is 1-based, and an ASDF mapping 0-based.
            let mapping: Vec<i32> = perm.outperm().iter().map(|&i| (i - 1) as i32).collect();
            return write_asdf_remap_axes(w, perm.nin() as i32, &mapping, mapinv, name);
        }
        Err(AstError::new(
            ErrorCode::Inter,
            "not written by the test writer",
        ))
    }

    /// A writer at PreserveName `preserve_name`, with the test writer of a
    /// Mapping.
    pub(in crate::channel::yamlchan) fn writer(preserve_name: bool) -> Writer {
        Writer::new(preserve_name, write_mapping)
    }
}
