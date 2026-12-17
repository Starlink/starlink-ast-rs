// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Reading an Object in the NATIVE encoding: the description a Native dump
//! holds, read from the KeyMap tree of a YAML document.
//!
//! A mapping tagged with an AST class, `tag:starlink.ac.uk:ast/<class>`, is
//! an Object of that class.
//! Its entries are its items, in the order the document has them: an entry
//! whose value is a mapping is an item holding a nested Object, which must
//! be tagged with an AST class, and any other entry an item whose value is
//! text; an `IsA` entry marks the end of a class's items.
//! Item names are read without regard to case, and a key that the reading
//! of the YAML has made unique within its mapping (`IsA%1%` for a second
//! `IsA`) is read under the key the document has.
//!
//! The text of an item is the text of a quoted scalar as the document
//! writes it.
//! A plain scalar's is its value spelled as a Native dump spells it: a
//! finite double with 17 significant digits, so that the value read is the
//! value written, and any other value as the KeyMap gives it as a string
//! (`<bad>` for `.nan`, `inf` for `.inf`, `1` for `true`), except that a
//! plain decimal integer too large for an integer is its text, so that a
//! 64-bit integer keeps all its digits.
//! A number written quoted is therefore read as the number, and a string
//! that looks like a number keeps its text.
//!
//! The items are then read as a Channel reads those of a Native dump, by
//! the same loaders, with the same errors, and with the same warnings for
//! items no loader reads.

// C: yamlchan.c at fb22aae3. `ReadNative` :9389, `GetNativeClass` :4818,
// `GetNextData` :4898, the Channel's `Read` and `ReadClassData` reached
// through `parent_read`.
//
// C walks the tree by storing in each nested KeyMap a pointer to its parent
// (`PARENT_KM`) and the index of the entry it was read from
// (`PARENT_INDEX`), and removing them when the nested Object ends. The port
// keeps a stack of the KeyMaps being read instead, so the tree is not
// changed; those two keys are still skipped, as C skips them, should a
// document have them.

use super::super::emit::AST_TAG;
use super::super::read_error;
use super::super::tree::{ANON_TYPE, ASDF_CLASS_KEY, SEQ_TYPE, SOURCE_TEXT};
use crate::channel::base::ChannelBase;
use crate::constants::BAD_VALUE;
use crate::error::{AstResult, ErrorCode};
use crate::keymap::{AstType, KeyMap};
use crate::serial::AnyObject;
use crate::serial::native_stream::{Datum, Input};
use crate::serial::native_write::{DBL_DIG, format_double_g_signed};

/// The keys of a KeyMap of the tree that hold what the reading of the YAML
/// records about the mapping, not an item.
// C: the keys `GetNextData` skips.
const BOOKKEEPING: [&str; 5] = [
    "PARENT_KM",
    "PARENT_INDEX",
    ASDF_CLASS_KEY,
    "PREVIOUS_KEY",
    SOURCE_TEXT,
];

/// The Object the mapping `km` of the tree describes, or `None` if `km` is
/// not tagged with an AST class.
///
/// The warnings for items no loader reads are added to those of `base`.
///
/// # Errors
///
/// The errors a Channel gives reading a Native dump, and
/// [`ErrorCode::Badin`] for an item whose value is a mapping or sequence
/// not tagged with an AST class; each followed by a message that the error
/// occurred reading a native AST Object.
// C: `ReadNative` (:9389).
pub(crate) fn read_native(base: &mut ChannelBase, km: &KeyMap) -> AstResult<Option<AnyObject>> {
    let result = (|| {
        let Some(class) = native_class(km)? else {
            return Ok(None);
        };
        let mut items = Items {
            pending: Some((km, class)),
            stack: Vec::new(),
        };
        let mut next = || items.next();
        let read = base.read_described("YamlChan", Input::Items(&mut next));
        base.warnings.extend(read.warnings);
        read.result
    })();
    result.map_err(|e| e.with_context("Error occurred when reading a native AST object."))
}

/// The AST class of the Object the mapping `km` holds, or `None` if it is
/// not tagged with an AST class.
///
/// # Errors
///
/// [`ErrorCode::Inter`] if `km` records no tag, or a blank one.
// C: `GetNativeClass` (:4818).
fn native_class(km: &KeyMap) -> AstResult<Option<String>> {
    let Some(class) = km.get_0c(ASDF_CLASS_KEY)? else {
        return Err(read_error(
            ErrorCode::Inter,
            "No ASDFclass found in KeyMap (internal AST programming error)",
        ));
    };
    // C: `astChrLen`, the length without the trailing characters that are
    // white space or not printable (`isspace`, `!isprint` in the "C"
    // locale): every character but an ASCII graphic one.
    if class
        .trim_end_matches(|c: char| !c.is_ascii_graphic())
        .is_empty()
    {
        return Err(read_error(
            ErrorCode::Inter,
            "Blank ASDFclass found in KeyMap (internal AST programming error)",
        ));
    }
    if class == ANON_TYPE || class == SEQ_TYPE {
        return Ok(None);
    }
    Ok(class.strip_prefix(AST_TAG).map(str::to_string))
}

/// A mapping of the tree being read as an Object.
struct Level<'a> {
    km: &'a KeyMap,
    /// The Object's class.
    class: String,
    /// The keys of `km`, in the order of the document.
    keys: Vec<String>,
    /// The index in `keys` of the next entry to read.
    next: usize,
}

/// The data items of an Object held in the tree, as a Channel reads them.
// C: `GetNextData` (:4898), with `this->obj` and `this->index` the top of
// `stack`.
struct Items<'a> {
    /// A mapping whose `begin` is the next item, with its class.
    pending: Option<(&'a KeyMap, String)>,
    /// The mappings being read, innermost last.
    stack: Vec<Level<'a>>,
}

impl<'a> Items<'a> {
    /// The next data item, `None` once the Object has ended.
    fn next(&mut self) -> AstResult<Option<Datum>> {
        if let Some((km, class)) = self.pending.take() {
            self.stack.push(Level {
                km,
                class: class.clone(),
                keys: km.sorted_keys(),
                next: 0,
            });
            return Ok(Some(datum("begin".to_string(), Some(class), String::new())));
        }
        let Some(level) = self.stack.last_mut() else {
            return Ok(None);
        };
        while level
            .keys
            .get(level.next)
            .is_some_and(|key| BOOKKEEPING.contains(&key.as_str()))
        {
            level.next += 1;
        }
        let Some(key) = level.keys.get(level.next) else {
            let level = self.stack.pop().expect("a level is being read");
            return Ok(Some(datum(
                "end".to_string(),
                Some(level.class),
                String::new(),
            )));
        };
        level.next += 1;
        let km = level.km;
        let written = item_key(key);
        let name = written.to_ascii_lowercase();
        if km.map_type(key)? != AstType::Object {
            let text = item_text(km, key)?;
            return Ok(Some(datum(name, Some(text), written.to_string())));
        }
        // C: `astMapGet0A`, the first KeyMap of the entry.
        let child = km
            .entry_view(key)
            .and_then(|(_, key_maps)| key_maps.into_iter().next());
        let class = match child {
            Some(child) => native_class(child)?.map(|class| (child, class)),
            None => None,
        };
        let Some(pending) = class else {
            return Err(read_error(
                ErrorCode::Badin,
                &format!(
                    "The value of \"{name}\" is a YAML mapping or sequence that is not tagged \
                     as an AST Object."
                ),
            ));
        };
        self.pending = Some(pending);
        Ok(Some(datum(name, None, written.to_string())))
    }
}

/// A data item called `name`, written `key`, with the text `val`.
// The loaders read an item from its text (`NodeItem::text`), as C's
// `astRead<Type>` functions read the string `GetNextData` gives, so the
// text stands in for the Native value from which the description's value is
// parsed, unquoted.
fn datum(name: String, val: Option<String>, key: String) -> Datum {
    Datum {
        raw: val.clone().unwrap_or_default(),
        name,
        val,
        key,
        comment: None,
    }
}

/// The key `key` as the document wrote it, without the `%<n>%` suffix that
/// the reading of the YAML adds to make a repeated key unique.
// C: `GetNextData` (:5105-5108): a key whose first `%` comes before its
// last character, which is a `%`, ends before that first `%`.
fn item_key(key: &str) -> &str {
    match key.find('%') {
        Some(start) if key.ends_with('%') && start < key.len() - 1 => &key[..start],
        _ => key,
    }
}

/// The text of the item `key` of `km`, which does not hold an Object.
// C: `GetNextData` (:5131-5143).
fn item_text(km: &KeyMap, key: &str) -> AstResult<String> {
    if let Some(AnyObject::KeyMap(texts)) = km.object(SOURCE_TEXT)
        && let Some(text) = texts.get_0c(key)?
    {
        return Ok(text);
    }
    if km.map_type(key)? == AstType::Double
        && let Some(value) = km.get_0d(key)?
        && value != BAD_VALUE
        && value.is_finite()
    {
        return Ok(format_double_g_signed(value, DBL_DIG));
    }
    Ok(km.get_0c(key)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tag of `km` as [`native_class`] reads it.
    fn class_of(tag: &str) -> AstResult<Option<String>> {
        let mut km = KeyMap::new();
        km.put_0c(ASDF_CLASS_KEY, tag, None)?;
        native_class(&km)
    }

    /// A tag of nothing but white space, a vertical tab among it, or of
    /// characters that are not printable, is blank, as `astChrLen` finds it.
    #[test]
    fn a_tag_of_space_or_unprintable_characters_is_blank() {
        for tag in ["", " ", "\x0b", " \t\x0b\x0c\r\n", "\x01\x7f", "\u{e9}"] {
            let err = class_of(tag).unwrap_err();
            assert_eq!(err.code(), ErrorCode::Inter, "{tag:?}");
            assert!(err.message().contains("Blank ASDFclass"), "{tag:?}");
        }
        assert_eq!(
            class_of(&format!("{AST_TAG}ZoomMap\x0b")).unwrap(),
            Some("ZoomMap\x0b".to_string())
        );
    }
}
