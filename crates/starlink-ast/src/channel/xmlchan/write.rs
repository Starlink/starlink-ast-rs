// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Writing an Object's description as XML: the element tree rendered as
//! text, and the text cut into lines no longer than XmlLength.

// C: xmlchan.c `WriteBegin` (:12156), `WriteIsA` (:12854), `WriteInt`
// (:12560), `WriteDouble` (:12269), `WriteString` (:13086), `WriteObject`
// (:12948) and `WriteEnd` (:12427), which build the element tree that
// xml.c `astXmlFormat` and `astXmlShow` turn into text; `OutputText`
// (:6031) cuts the lines.

use quick_xml::Writer;
use quick_xml::events::attributes::Attribute;
use quick_xml::events::{BytesComment, BytesEnd, BytesStart, Event};
use quick_xml::name::QName;

use super::XMLNS;
use super::tree::add_escapes;
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::serial::native_write::{DBL_DIG, format_double_g, use_item};
use crate::serial::{Node, NodeValue};

/// The spaces each level of elements is indented by when Indent is set.
// C: xml.c `IND_INC` (:75).
const IND_INC: usize = 3;

/// The value written for the bad value.
// C: xmlchan.c `BAD_STRING`.
const BAD_STRING: &str = "<bad>";

/// The XmlChan attributes that decide how a description is written.
pub(crate) struct XmlRenderOptions<'a> {
    /// Whether each element starts a line, indented by its depth.
    pub indent: bool,
    /// Whether class descriptions and value comments are written.
    pub comment: bool,
    /// The Full attribute: which unset values are written.
    pub full: i32,
    /// Whether each string value carries `quoted="true"`.
    pub quoted: bool,
    /// The namespace prefix of every element, or empty for none.
    pub prefix: &'a str,
}

/// How a nested Object is written: the item it is the value of.
struct ObjectItem<'a> {
    /// The item's name, written as the element's `label`.
    label: &'a str,
    /// Whether the value is set; an unset Object is written as an empty
    /// shell marked as a default.
    set: bool,
    /// The item's comment.
    comment: Option<&'a str>,
}

/// An element whose start tag is held back until its first content is
/// written, so that one with no content is written as an empty element.
struct OpenElement<'a> {
    /// The start tag, until it is written.
    start: Option<BytesStart<'a>>,
    /// The element's name.
    name: String,
}

impl OpenElement<'_> {
    /// Write the start tag if it has not been written.
    fn open(&mut self, writer: &mut Writer<Vec<u8>>) -> AstResult<()> {
        match self.start.take() {
            Some(start) => write_event(writer, Event::Start(start)),
            None => Ok(()),
        }
    }

    /// Write the end tag, or the whole element as an empty element if it
    /// has no content.
    fn close(self, writer: &mut Writer<Vec<u8>>) -> AstResult<()> {
        match self.start {
            Some(start) => write_event(writer, Event::Empty(start)),
            None => write_event(writer, Event::End(BytesEnd::new(self.name))),
        }
    }
}

/// The XML text of the description `node`, its lines separated by `\n`.
pub(crate) fn render(node: &Node, options: &XmlRenderOptions<'_>) -> AstResult<String> {
    // C: xmlchan.c `WriteEnd` (:12497-12501) shows the tree with
    // `astXmlShow` when Indent is set and with `astXmlFormat` otherwise.
    let mut writer = if options.indent {
        Writer::new_with_indent(Vec::new(), ' ', IND_INC)
    } else {
        Writer::new(Vec::new())
    };
    write_object(&mut writer, node, None, options.full, options)?;
    String::from_utf8(writer.into_inner()).map_err(|e| {
        AstError::new(
            ErrorCode::Inter,
            format!("astWrite(XmlChan): the XML text is not UTF-8: {e} (internal AST programming error)."),
        )
    })
}

/// The name of an element of class or tag `name`, with the prefix.
fn element_name(name: &str, options: &XmlRenderOptions<'_>) -> String {
    if options.prefix.is_empty() {
        name.to_string()
    } else {
        format!("{}:{name}", options.prefix)
    }
}

/// The attribute `name` with the value `value`, its special characters
/// escaped.
fn attribute<'a>(name: &'a str, value: &str) -> Attribute<'a> {
    Attribute {
        key: QName(name),
        value: add_escapes(value).into(),
    }
}

/// Write one event to the buffer.
fn write_event(writer: &mut Writer<Vec<u8>>, event: Event<'_>) -> AstResult<()> {
    writer.write_event(event).map_err(|e| {
        AstError::new(
            ErrorCode::Inter,
            format!("astWrite(XmlChan): {e} (internal AST programming error)."),
        )
    })
}

/// Write the element of the Object `node`, the value of `item` or the
/// top-level Object when `item` is `None`, at Full `full`.
fn write_object(
    writer: &mut Writer<Vec<u8>>,
    node: &Node,
    item: Option<ObjectItem<'_>>,
    full: i32,
    options: &XmlRenderOptions<'_>,
) -> AstResult<()> {
    // C: xmlchan.c `WriteBegin` (:12156-12267).
    let name = element_name(&node.class, options);
    let mut start = BytesStart::new(name.clone());
    let set = match &item {
        None => {
            let xmlns = if options.prefix.is_empty() {
                "xmlns".to_string()
            } else {
                format!("xmlns:{}", options.prefix)
            };
            start.push_attribute(attribute(xmlns.as_str(), XMLNS));
            true
        }
        Some(item) => {
            start.push_attribute(attribute("label", item.label));
            if !item.set {
                start.push_attribute(attribute("default", "true"));
            }
            // C: xmlchan.c:12258 tests the usage comment's pointer alone.
            if options.comment
                && let Some(comment) = item.comment
            {
                start.push_attribute(attribute("desc", comment));
            }
            item.set
        }
    };
    let mut elem = OpenElement {
        start: Some(start),
        name,
    };
    if options.comment
        && let Some(comment) = node.class_comment.as_deref()
        && !comment.is_empty()
    {
        elem.open(writer)?;
        let comment = BytesComment::new(comment).map_err(|_| {
            AstError::new(
                ErrorCode::Inter,
                format!(
                    "astWrite(XmlChan): the class comment \"{comment}\" would end an XML \
                     comment (internal AST programming error)."
                ),
            )
        })?;
        write_event(writer, Event::Comment(comment))?;
    }

    // C: the items of an unset Object are not written (`objectset` in each
    // Write function).
    if set {
        // C: XmlChan `write_isa`, cleared by `WriteBegin` and `WriteIsA` and
        // set by each item written.
        let mut write_isa = false;
        for entry in &node.items {
            if entry.key == "IsA" {
                // C: xmlchan.c `WriteIsA` (:12854-12946).
                if (write_isa || full > 0)
                    && let NodeValue::String(class) = &entry.value
                {
                    elem.open(writer)?;
                    let mut isa = BytesStart::new(element_name("_isa", options));
                    isa.push_attribute(attribute("class", class.as_str()));
                    push_desc(&mut isa, entry.comment.as_deref(), options);
                    write_event(writer, Event::Empty(isa))?;
                }
                write_isa = false;
                continue;
            }
            if !use_item(entry, full) {
                continue;
            }
            elem.open(writer)?;
            let (value, set) = match &entry.value {
                NodeValue::Unset(inner) => (&**inner, false),
                value => (value, true),
            };
            match value {
                NodeValue::Object(child) => {
                    // C: xmlchan.c `WriteObject` (:12948-13084). A class
                    // that caps Full for a nested Object writes it with
                    // Full -1 unless Full is positive.
                    let child_full = if child.full_capped && full <= 0 {
                        -1
                    } else {
                        full
                    };
                    let child_item = ObjectItem {
                        label: &entry.key,
                        set,
                        comment: entry.comment.as_deref(),
                    };
                    write_object(writer, child, Some(child_item), child_full, options)?;
                }
                scalar => write_value(
                    writer,
                    &entry.key,
                    scalar,
                    set,
                    entry.comment.as_deref(),
                    options,
                )?,
            }
            write_isa = true;
        }
    }

    // C: xmlchan.c `WriteEnd` (:12427).
    elem.close(writer)
}

/// Add the `desc` attribute of a value's or class's comment, when comments
/// are written and the comment is not empty.
fn push_desc(start: &mut BytesStart<'_>, comment: Option<&str>, options: &XmlRenderOptions<'_>) {
    if options.comment
        && let Some(comment) = comment
        && !comment.is_empty()
    {
        start.push_attribute(attribute("desc", comment));
    }
}

/// Write the `_attribute` element of the scalar value `value` of the item
/// `name`.
// C: xmlchan.c `WriteInt` (:12560), `WriteDouble` (:12269) and
// `WriteString` (:13086).
fn write_value(
    writer: &mut Writer<Vec<u8>>,
    name: &str,
    value: &NodeValue,
    set: bool,
    comment: Option<&str>,
    options: &XmlRenderOptions<'_>,
) -> AstResult<()> {
    let mut start = BytesStart::new(element_name("_attribute", options));
    start.push_attribute(attribute("name", name));
    let text = match value {
        NodeValue::Int(v) => v.to_string(),
        NodeValue::Double(v) if *v == BAD_VALUE => BAD_STRING.to_string(),
        NodeValue::Double(v) => format_double_g(*v, DBL_DIG),
        NodeValue::String(s) => {
            if options.quoted {
                start.push_attribute(attribute("quoted", "true"));
            }
            s.clone()
        }
        NodeValue::Object(_) | NodeValue::Unset(_) => {
            return Err(AstError::new(
                ErrorCode::Inter,
                format!(
                    "astWrite(XmlChan): item \"{name}\" is not a scalar value (internal AST \
                     programming error)."
                ),
            ));
        }
    };
    start.push_attribute(attribute("value", text.as_str()));
    push_desc(&mut start, comment, options);
    if !set {
        start.push_attribute(attribute("default", "true"));
    }
    write_event(writer, Event::Empty(start))
}

/// Pass `text` to `put` in pieces no longer than `mxlen` bytes, or whole
/// when `mxlen` is less than 1; a piece whose cut is moved past a
/// multi-byte character, as below, can be up to three bytes longer.
///
/// A piece ends, where it can, at the end of a quoted attribute value or
/// before a space, and is not ended inside a quoted value that has been
/// closed on the line.
/// A line with neither ends after its last `>` outside a quoted value, and
/// one with none of these is cut where the length runs out.
/// A quoted value open where a piece ends is still open at the start of the
/// next piece, and only what lies on the current piece decides where it
/// ends.
/// A cut that would fall inside a multi-byte UTF-8 character falls after
/// it.
// C: xmlchan.c `OutputText` (:6031-6195), line for line, with one
// difference: C counts bytes and may cut a character of several bytes in
// two, which a `&str` sink cannot receive, so the port cuts after the
// character instead.
pub(crate) fn output_text(
    text: &str,
    mxlen: i32,
    put: &mut dyn FnMut(&str) -> AstResult<()>,
) -> AstResult<()> {
    if mxlen < 1 {
        return put(text);
    }
    let bytes = text.as_bytes();
    let mxlen = mxlen as usize;
    let mut quote: Option<u8> = None;
    let mut spacequote: Option<u8> = None;
    let mut lastend: Option<usize> = None;
    let mut lastgt: Option<usize> = None;
    let mut lastspace: Option<usize> = None;
    let mut len = 0usize;
    let mut linestart = 0usize;
    let mut next = 0usize;
    while next < bytes.len() {
        let c = next;
        next = c + 1;
        let ch = bytes[c];

        // Note whether this is inside a quoted value, the position of the
        // last closing quote, and the position after the last `>` outside
        // a quoted value.
        match quote {
            None => {
                if ch == b'"' || ch == b'\'' {
                    quote = Some(ch);
                } else if ch == b'>' {
                    lastgt = Some(c + 1);
                }
            }
            Some(q) => {
                if ch == q {
                    quote = None;
                    lastend = Some(c);
                }
            }
        }

        // C `isspace` in the "C" locale; note the quote open at the space.
        if matches!(ch, b' ' | b'\t' | b'\n' | b'\x0B' | b'\x0C' | b'\r') {
            lastspace = Some(c);
            spacequote = quote;
        }

        // The cut, and the quote open there, which the next line starts in.
        len += 1;
        let mut newquote: Option<u8> = None;
        let breakat = if len + 2 >= mxlen {
            if quote.is_none() || lastend.is_none() {
                match (lastend, lastspace) {
                    (Some(end), Some(space)) => {
                        if end > space {
                            Some(end + 1)
                        } else {
                            newquote = spacequote;
                            Some(space)
                        }
                    }
                    (Some(end), None) => Some(end + 1),
                    (None, Some(space)) => {
                        newquote = spacequote;
                        Some(space)
                    }
                    (None, None) => {
                        if lastgt.is_some() {
                            lastgt
                        } else {
                            newquote = quote;
                            Some(c)
                        }
                    }
                }
            } else {
                lastend.map(|end| end + 1)
            }
        } else {
            None
        };

        if let Some(mut breakat) = breakat {
            while !text.is_char_boundary(breakat) {
                breakat += 1;
            }
            put(&text[linestart..breakat])?;
            // C sets `c` to the cut, so the loop's increment skips the
            // character at the cut. The positions noted on the line just
            // written are forgotten.
            next = breakat + 1;
            linestart = breakat;
            len = 0;
            quote = newquote;
            lastend = None;
            lastgt = None;
            lastspace = None;
        }
    }
    if linestart < bytes.len() {
        put(&text[linestart..])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pieces `output_text` passes for `text` at `mxlen`.
    fn pieces(text: &str, mxlen: i32) -> Vec<String> {
        let mut out = Vec::new();
        output_text(text, mxlen, &mut |l| {
            out.push(l.to_string());
            Ok(())
        })
        .unwrap();
        out
    }

    #[test]
    fn no_limit_passes_the_text_whole() {
        assert_eq!(pieces("<a b=\"c d\"/>", 0), ["<a b=\"c d\"/>"]);
        assert_eq!(pieces("", 0), [""]);
    }

    #[test]
    fn a_cut_falls_after_a_closing_quote_or_before_a_space() {
        let text = "<FrameSet xmlns=\"http://www.starlink.ac.uk/ast/xml/\"><_attribute name=\"Nframe\" value=\"2\"/>";
        let got = pieces(text, 60);
        assert_eq!(
            got,
            [
                "<FrameSet xmlns=\"http://www.starlink.ac.uk/ast/xml/\"",
                "><_attribute name=\"Nframe\" value=\"2\"/>",
            ]
        );
        assert_eq!(got.concat(), text);
    }

    #[test]
    fn a_short_limit_terminates_and_keeps_every_byte() {
        let text = "<FrameSet xmlns=\"http://www.starlink.ac.uk/ast/xml/\"><Frame label=\"Frm1\"/>";
        let got = pieces(text, 10);
        assert_eq!(got.concat(), text);
        assert_eq!(got[0], "<FrameS");
        assert!(got.iter().skip(1).all(|p| !p.is_empty()), "{got:?}");
        assert!(got.iter().all(|p| p.len() <= 10), "{got:?}");
    }

    #[test]
    fn a_cut_inside_a_character_falls_after_it() {
        let text = "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}";
        let got = pieces(text, 5);
        // Each cut is due at the third byte of a piece; the second and
        // third fall inside a character and move after it.
        assert_eq!(got, ["\u{e9}", "\u{e9}\u{e9}", "\u{e9}\u{e9}"]);
        assert_eq!(got.concat(), text);
    }
}
