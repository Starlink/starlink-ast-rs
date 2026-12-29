// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Writing an Object in the NATIVE encoding: the description a Native dump
//! holds, written as YAML.
//!
//! The document holds one mapping, with no tag, whose one entry is the
//! Object under its class name.
//! An Object is a block mapping tagged with its class, `!ZoomMap` under the
//! document's `%TAG` directive for the AST tags, holding its items in the
//! order a Native dump has them: each scalar item is a `name: value` entry,
//! each `IsA` marker an `IsA: <class>` entry, and each nested Object an entry
//! whose key is the item's name and whose value is the Object's own mapping.
//! The same name may occur more than once in one mapping, as it may in a
//! Native dump.
//!
//! The items written, and the `IsA` markers, are those a Native dump at the
//! YamlChan's Full writes, but YAML has no comments: an item a Native dump
//! writes as a commented-out default is not written at all, and nor is any
//! comment.
//! Such an item still counts as written when deciding whether the next `IsA`
//! marker is, so Full changes which markers appear.
//!
//! Strings are single-quoted, unless they hold a character the emitter can
//! write only escaped, such as a tab or a character outside ASCII, when they
//! are double-quoted with escapes.
//! Integers are plain decimal, and doubles are plain, with every significant
//! digit and a decimal point (see [`fmt_double`](super::super::emit::fmt_double)).
//! `IsA` markers and keys are plain.

// C: yamlchan.c at 7e348462. `Write` :2335 (the NATIVE branch), `WriteBegin`
// :19889, `WriteEnd` :20080, `WriteIsA` :20360, `WriteObject` :20438,
// `WriteInt` :20130, `WriteInt64` :20245, `WriteDouble` :19963, `WriteString`
// :20572, `Use` :15607.
//
// C's `objectset` flag, cleared by `WriteObject` for an Object written with
// `set` zero, stops every item and marker inside it being written, leaving an
// empty tagged mapping. No class writes an Object item unset (every
// `astWriteObject` outside the channel classes passes `set` 1), so that path
// cannot be reached from C, and an unset Object item here is treated as the
// Native renderer treats it: it is not entered, and, as the comment line a
// Native dump writes for it has no YAML form, nothing is written for it.
//
// C's `write_isa` and `Use` are the Native renderer's rules, which
// `item_steps` holds for both.

use super::super::YamlEncoding;
use super::super::emit::{
    Out, end_yaml_node, start_yaml_mapping, store_yaml_0c, store_yaml_0d, store_yaml_0k,
    write_document,
};
use crate::channel::base::ChannelBase;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::serial::native_write::{ItemStep, item_steps};
use crate::serial::{Node, NodeValue};

/// Write the document of the Object described by `node` to the sink of
/// `base`, with the Channel's Indent and Full, and give the number of
/// Objects written, 1.
///
/// # Errors
///
/// [`ErrorCode::Lyaml`] if the emitter refuses an event or the sink fails,
/// the sink's messages coming first.
// C: yamlchan.c `Write` (:2335), NATIVE branch: an anonymous mapping holding
// the Object, which `WriteBegin` keys by its class name at the top level.
pub(crate) fn write_native_document(base: &mut ChannelBase, node: &Node) -> AstResult<usize> {
    let indent = base.config.indent();
    let full = base.config.full() as i32;
    write_document(base, indent, YamlEncoding::Native, |out| {
        start_yaml_mapping(out, YamlEncoding::Native, None, None)?;
        write_object(out, &node.class, node, full)?;
        end_yaml_node(out, false)
    })?;
    Ok(1)
}

/// Write the Object `node` as the value of `key`, the class name if `key` is
/// empty, with the Channel's Full being `full`.
// C: yamlchan.c `WriteBegin` (:19889), the Object's items through the
// `Write*` functions, and `WriteEnd` (:20080). `WriteObject` (:20438) passes
// an empty item name on as none, which `WriteBegin` replaces by the class.
fn write_object(out: &mut Out<'_>, key: &str, node: &Node, full: i32) -> AstResult<()> {
    let key = if key.is_empty() { &node.class } else { key };
    start_yaml_mapping(out, YamlEncoding::Native, Some(key), Some(&node.class))?;
    for step in item_steps(node, full) {
        match step {
            // C: `WriteIsA` (:20360), through `StoreYaml0C` unquoted.
            ItemStep::IsA { class, .. } => store_yaml_0c(out, Some("IsA"), false, class, None)?,
            // An unset item is used, so it counts for the next `IsA`, but
            // `StoreYaml0*` return without writing when `set` is zero; see
            // the module comment for an unset Object.
            ItemStep::Value { set: false, .. } | ItemStep::Object { set: false, .. } => {}
            ItemStep::Value { item, value, .. } => write_value(out, &item.key, value)?,
            ItemStep::Object {
                item, child, full, ..
            } => write_object(out, &item.key, child, full)?,
        }
    }
    end_yaml_node(out, false)
}

/// Write the set scalar `value` of the item `name`.
// C: `WriteInt` (:20130) and `WriteInt64` (:20245), both a plain decimal
// through `StoreYaml0I` and `StoreYaml0K`; `WriteDouble` (:19963) through
// `StoreYaml0D` with `exact` 1; `WriteString` (:20572) through `StoreYaml0C`
// single-quoted.
fn write_value(out: &mut Out<'_>, name: &str, value: &NodeValue) -> AstResult<()> {
    match value {
        NodeValue::Int(v) => store_yaml_0k(out, Some(name), *v),
        NodeValue::Double(v) => store_yaml_0d(out, Some(name), *v, true),
        NodeValue::String(s) => store_yaml_0c(out, Some(name), true, s, None),
        NodeValue::Object(_) | NodeValue::Unset(_) => Err(AstError::new(
            ErrorCode::Inter,
            format!(
                "astWrite(YamlChan): The item '{name}' is not a scalar (internal AST \
                 programming error)."
            ),
        )),
    }
}
