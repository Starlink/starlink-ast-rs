// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The description of an Object made from its XML element, and the check,
//! once the Object is loaded, that the element held nothing the loaders did
//! not use.
//!
//! An `_attribute` element becomes a value, an `_isa` element a class
//! boundary and any other element a nested Object, the item its `label`
//! names; an element with `default="true"` is a value or Object that the
//! loaders never use.
//! Comments are dropped; character data, CDATA sections and processing
//! instructions make no item, and are reported by [`report_leftovers`].

// C: xmlchan.c. The loaders read an XmlChan's element through `ReadClassData`
// (:7138), `FindAttribute` (:4045), `FindObject` (:4456) and the
// `Read<Type>` functions (:7236-7781); each item a loader reads is taken
// out of the element with `Remove` (:8900), which reports what is left in
// it. The port converts the whole element first, lets the loaders read the
// description as they read a Native one, and then reports what no loader
// read, nested Objects first and otherwise in document order; C reports in
// the order the loaders read, which differs only when a description has
// leftovers in more than one place.

use super::tree::{XmlElement, XmlItem, is_blank, tag_text as format_tag};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::serial::native_read::parse_scalar_value;
use crate::serial::node::{Node, NodeItem, NodeValue, ReadFlag};

/// The name of an element holding a value.
// C: xmlchan.c ATTR.
const ATTR: &str = "_attribute";

/// The name of an element marking a class boundary.
// C: xmlchan.c ISA.
const ISA: &str = "_isa";

/// An [`ErrorCode::Badin`] error of an XmlChan read.
fn badin(message: String) -> AstError {
    AstError::new(ErrorCode::Badin, format!("astRead(XmlChan): {message}"))
}

/// The value of the attribute `name` of `elem`, matched on the local part
/// of each attribute's name, case-sensitively.
// C: xml.c `FindAttribute` (:3818), given a name without a prefix, compares
// the local name with strcmp and accepts any prefix.
fn attribute<'a>(elem: &'a XmlElement, name: &str) -> Option<&'a str> {
    elem.attrs
        .iter()
        .find(|(key, _)| key.rsplit(':').next() == Some(name))
        .map(|(_, value)| value.as_str())
}

/// Whether `elem` stands for a value or Object left at its default.
// C: xmlchan.c tests `DEFAULT` against `TRUE` with strcmp (:4128-4129, :8968-8971).
fn is_default(elem: &XmlElement) -> bool {
    attribute(elem, "default") == Some("true")
}

/// The opening tag of `elem`, as an error message quotes it: `<name .../>`
/// when it has no content and `<name ...>` otherwise.
// C: xmlchan.c `GetTag` (:5040) with `opening` set, through xml.c
// `FormatTag` (:4164).
pub(crate) fn tag_text(elem: &XmlElement) -> String {
    format_tag(
        elem.prefix.as_deref(),
        &elem.name,
        &elem.declarations,
        &elem.attrs,
        elem.items.is_empty(),
    )
}

/// Whether `uri` is the namespace of an IVOA (STC-X) element: one that
/// holds `STC`, `stc`, `IVOA` or `ivoa`.
// C: xmlchan.c `FindIVOAClass` (:4314-4325).
pub(crate) fn is_ivoa_namespace(uri: &str) -> bool {
    ["STC", "stc", "IVOA", "ivoa"]
        .iter()
        .any(|part| uri.contains(part))
}

/// The description of the Object `elem` holds, its class the element's
/// name.
///
/// `saw_quoted` is set when a value that is not a default carries a
/// `quoted` attribute.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for an `_attribute` element without a `value`, or
/// an `_isa` element without a `class`.
pub(crate) fn node_from_element(elem: &XmlElement, saw_quoted: &mut bool) -> AstResult<Node> {
    let mut node = Node::new(&elem.name);
    for item in &elem.items {
        let XmlItem::Element(child) = item else {
            continue;
        };
        let default = is_default(child);
        if child.name == ATTR {
            let name = attribute(child, "name").unwrap_or("");
            // C reports a missing value when a loader asks for the value
            // (xmlchan.c:7342, :7451, :7561, :7769), naming it as the loader
            // does, in lower case.
            let Some(value) = attribute(child, "value") else {
                return Err(badin(format!(
                    "No value for attribute \"{}\" within element \"{}\".",
                    name.to_ascii_lowercase(),
                    tag_text(child)
                )));
            };
            let quoted = attribute(child, "quoted").is_some();
            // C: `ReadString` (:7758-7762) notes the `quoted` attribute of a
            // value it reads; it never reads a default.
            if quoted && !default {
                *saw_quoted = true;
            }
            let parsed = if quoted {
                NodeValue::String(value.to_string())
            } else {
                parse_scalar_value(value)
            };
            node.items.push(NodeItem {
                key: name.to_string(),
                value: if default {
                    NodeValue::Unset(Box::new(parsed))
                } else {
                    parsed
                },
                text: Some(value.to_string()),
                comment: attribute(child, "desc").map(str::to_string),
                read: ReadFlag::default(),
                helpful: true,
            });
        } else if child.name == ISA {
            // C: `FindNextIsA` (:4436-4444).
            let Some(class) = attribute(child, "class") else {
                return Err(badin(format!(
                    "The tag {} does not include a \"class\" attribute.",
                    tag_text(child)
                )));
            };
            node.push_isa(class, attribute(child, "desc").map(str::to_string));
        } else {
            let nested = NodeValue::Object(Box::new(node_from_element(child, saw_quoted)?));
            node.items.push(NodeItem {
                key: attribute(child, "label").unwrap_or("").to_string(),
                value: if default {
                    NodeValue::Unset(Box::new(nested))
                } else {
                    nested
                },
                text: None,
                comment: None,
                read: ReadFlag::default(),
                helpful: true,
            });
        }
    }
    Ok(node)
}

/// Report the first thing in `elem` that no loader used, once the Object
/// `node` describes, made from `elem` by [`node_from_element`], is loaded.
///
/// The nested Objects and the values the loaders read, other than
/// defaults, are checked first, in order, each as an Object is; then the
/// items of `elem` in order: an element that is not a default or a class
/// boundary and that no loader read, character data that is not white
/// space, a CDATA section and a processing instruction are each an error.
///
/// # Errors
///
/// [`ErrorCode::Badin`] for the first such item.
// C: xmlchan.c `Remove` (:8900-9016), which `ReadObject` (:7658) runs on a
// nested Object's element as soon as it has read it, the `Read<Type>`
// functions on each value element they read (:7337, :7446, :7556, :7765),
// and `Read` (:7121) on the Object's own element after the load. C reads
// no default, so the content of a default that a loader looks up is not
// checked.
pub(crate) fn report_leftovers(elem: &XmlElement, node: &Node) -> AstResult<()> {
    let children = elem.items.iter().filter_map(|item| match item {
        XmlItem::Element(child) => Some(child),
        _ => None,
    });
    let mut read = Vec::new();
    for (child, item) in children.zip(&node.items) {
        read.push(item.read.get());
        if !item.read.get() {
            continue;
        }
        match &item.value {
            NodeValue::Object(nested) => report_leftovers(child, nested)?,
            NodeValue::Unset(_) => {}
            _ => report_unread(child, &[])?,
        }
    }
    report_unread(elem, &read)
}

/// Report the first item of `elem` that is not allowed to be left in it,
/// `read` saying, for each child element in order, whether a loader read
/// it; a child element past its end was not read.
// C: xmlchan.c `Remove` (:8966-9006).
fn report_unread(elem: &XmlElement, read: &[bool]) -> AstResult<()> {
    let class = &elem.name;
    let mut read = read.iter();
    for item in &elem.items {
        match item {
            XmlItem::Element(child) => {
                let was_read = read.next().copied().unwrap_or(false);
                if !was_read && !is_default(child) && child.name != ISA {
                    // C: xmlchan.c:8981.
                    return Err(badin(format!(
                        "The following tag was not recognised as valid input within a \
                         {class}: {}",
                        tag_text(child)
                    )));
                }
            }
            // C: xmlchan.c:8990.
            XmlItem::Text(text) if !is_blank(text) => {
                return Err(badin(format!(
                    "The following character data was not recognised as valid input \
                     within a {class}: {text}"
                )));
            }
            // C: xmlchan.c:8996.
            XmlItem::CData(text) => {
                return Err(badin(format!(
                    "The following CDATA section data was not recognised as valid input \
                     within a {class}: {text}"
                )));
            }
            // C: xmlchan.c:9002.
            XmlItem::Pi(text) => {
                return Err(badin(format!(
                    "The following processing instruction was not recognised as valid \
                     input within a {class}: <?{text}?>"
                )));
            }
            XmlItem::Text(_) | XmlItem::Comment(_) => {}
        }
    }
    Ok(())
}
