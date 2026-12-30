// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The XML element tree of an [`XmlChan`](super::XmlChan) and the reader
//! that takes one usable element at a time from the Channel's source.
//!
//! The source's lines are read as one text, with nothing between them and
//! empty lines passed over.
//! Each read stops at the end tag of the element it returns, so the rest of
//! the line it was in, and the elements around it that are still open, are
//! kept in a [`ReadContext`] for the next read.
//!
//! An element is usable when the caller's test accepts its local name and
//! namespace.
//! Every element the test is asked about that has no namespace is then put
//! in the AST namespace, which its content inherits.
//! With Skip set an element that is not usable is searched for a usable one
//! among its content; with Skip clear it is an error.
//!
//! An error message quotes the markup it is about as it is written, except
//! that the start tag of an element it names is rebuilt, with any namespace
//! the element was given.
//!
//! Attribute values and character data are decoded with the five predefined
//! entities and numeric character references, so a reference such as
//! `&#65;` gives the character it names, and any other entity reference is
//! not well-formed XML.
//! Namespace URIs are kept as they are written.
//! A carriage return before a line feed inside a source line is kept.

// C: xmlchan.c `GetNextChar` (:4939-5038) is the source adapter, and
// xml.c `ReadContent` (:6200-7100) the event rules; `IsUsable`
// (xmlchan.c:5258-5314) decides which elements are wanted and gives every
// element it is asked about with no namespace the AST namespace through
// `astXmlAddURI`. Messages quote C's `msg`, the markup as read, which is
// the raw event text quick-xml leaves in the read buffer.
//
// C's `RemoveEscapes` (xml.c:5493) replaces only the five predefined
// entities and leaves a numeric character reference, or any other entity
// reference, as it is written; `quick_xml::escape::unescape`, used here,
// decodes a numeric reference and refuses an unknown entity, which is then
// AST__XMLWF. C's `CleanText` (xml.c:973) turns "\r\n" into "\n" in
// character data; that is not done here, and only a source line holding
// an embedded CRLF would show it.
//
// quick-xml is run with `check_end_names` off and `allow_unmatched_ends`
// on, so it reports every end tag as it is written, whatever is open; the
// matching of end tags and the messages for those that do not match are the
// port's own, below. It does not trim text (`trim_text` off), reports
// `<a/>` as one `Empty` event (`expand_empty_elements` off), and splits
// character data at each entity reference into `Text` and `GeneralRef`
// events, which are joined again here before the text is decoded.

use std::io::{self, BufRead, Read};

use quick_xml::Reader;
use quick_xml::encoding::EncodingError;
use quick_xml::escape::unescape;
use quick_xml::events::{BytesStart, Event};

use super::XMLNS;
use crate::channel::base::ChannelBase;
use crate::constants::MAX_XML_NESTING;
use crate::error::{AstError, AstResult, ErrorCode};

/// An XML element and its content.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct XmlElement {
    /// The local name.
    pub name: String,
    /// The namespace prefix of the name, if it has one.
    pub prefix: Option<String>,
    /// The namespace URI the prefix, or the default namespace, resolves to.
    pub namespace: Option<String>,
    /// The namespaces this element declares, in order: `None` for the
    /// default namespace (`xmlns`), the prefix for `xmlns:<prefix>`.
    pub declarations: Vec<(Option<String>, String)>,
    /// The attributes other than the namespace declarations, by qualified
    /// name, in document order, their values decoded.
    pub attrs: Vec<(String, String)>,
    /// The content, in order.
    pub items: Vec<XmlItem>,
}

impl XmlElement {
    /// The opening tag: `<name .../>` when the element has no content and
    /// `<name ...>` otherwise, as [`tag_text`] formats it.
    // C: xml.c `FormatTag` (:4164) with `opening` set.
    pub(crate) fn tag(&self) -> String {
        tag_text(
            self.prefix.as_deref(),
            &self.name,
            &self.declarations,
            &self.attrs,
            self.items.is_empty(),
        )
    }

    /// The value of the attribute `name`, matched on the local part of each
    /// attribute's name, case-sensitively; `None` when there is none.
    // C: xml.c `astXmlGetAttributeValue` (:1691) through `FindAttribute`
    // (:3818), which, given a name without a prefix, compares the local
    // name with strcmp and accepts any prefix.
    pub(crate) fn attribute(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key.rsplit(':').next() == Some(name))
            .map(|(_, value)| value.as_str())
    }
}

impl XmlElement {
    /// The elements of the content, in order.
    #[cfg(test)]
    pub(crate) fn child_elements(&self) -> impl Iterator<Item = &XmlElement> {
        self.items.iter().filter_map(|item| match item {
            XmlItem::Element(child) => Some(child),
            _ => None,
        })
    }

    /// The text of the element when its content is one item of character
    /// data, white space or not; `None` for any other content, a CDATA
    /// section or an empty element included.
    // C: xml.c `astXmlGetValue` (:2341) with `report` zero, for an element:
    // the value of its one item when that is AST__XMLCHAR, which
    // `CheckType` (:3139) gives for AST__XMLWHITE and AST__XMLBLACK only.
    pub(crate) fn text(&self) -> Option<&str> {
        match self.items.as_slice() {
            [XmlItem::Text(text)] => Some(text),
            _ => None,
        }
    }

    /// The number of items of content.
    // C: xml.c `astXmlGetNitem`.
    pub(crate) fn nitem(&self) -> usize {
        self.items.len()
    }

    /// The item of content at index `i`, counted from zero.
    ///
    /// # Panics
    ///
    /// If `i` is not less than [`nitem`](Self::nitem).
    // C: xml.c `astXmlGetItem` (:1752).
    pub(crate) fn item(&self, i: usize) -> &XmlItem {
        &self.items[i]
    }
}

/// One item of an element's content.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum XmlItem {
    /// A child element.
    Element(XmlElement),
    /// Character data, decoded, as it is written, white space included.
    Text(String),
    /// The text of a CDATA section.
    CData(String),
    /// The text of a comment.
    Comment(String),
    /// The text of a processing instruction: its target, then any text.
    Pi(String),
}

impl XmlItem {
    /// The item as XML text, with no indentation: an element's opening tag,
    /// every item of its content, white space included, and its end tag;
    /// character data escaped; a CDATA section, comment or processing
    /// instruction as its markup.
    // C: xml.c `Format` (:3924) with `ind` -1, and `FormatTag` (:4164) for
    // the tags and markup.
    pub(crate) fn format(&self) -> String {
        match self {
            XmlItem::Element(elem) => {
                let mut text = elem.tag();
                if !elem.items.is_empty() {
                    for item in &elem.items {
                        text.push_str(&item.format());
                    }
                    text.push_str(&format!(
                        "</{}>",
                        qualified(elem.prefix.as_deref(), &elem.name)
                    ));
                }
                text
            }
            XmlItem::Text(data) => add_escapes(data),
            XmlItem::CData(data) => format!("<![CDATA[{data}]]>"),
            XmlItem::Comment(data) => format!("<!--{data}-->"),
            XmlItem::Pi(data) => format!("<?{data}?>"),
        }
    }

    /// Whether the item is character data that is all white space.
    // C: xml.c `astXmlCheckType( item, AST__XMLWHITE )`; `astXmlAddCharData`
    // (:975) makes character data an AST__XMLWHITE item when `isspace`
    // holds for every character.
    pub(crate) fn is_white(&self) -> bool {
        matches!(self, XmlItem::Text(text) if is_blank(text))
    }

    /// Whether the item is character data that is not all white space.
    // C: xml.c `astXmlCheckType( item, AST__XMLBLACK )`.
    pub(crate) fn is_black(&self) -> bool {
        matches!(self, XmlItem::Text(text) if !is_blank(text))
    }
}

/// Where a read stopped: the rest of the source line it was in, the
/// elements still open, outermost first, and what the document read so far
/// holds outside its elements.
///
/// A read that returns no element, or fails, ends the document, leaving only
/// the rest of the line.
/// A clone is empty, so that a copy of a Channel starts its source afresh.
// C: XmlChan `readcontext` and the static `getnextchar_buf`; `Copy` sets
// `readcontext` to NULL and `reset_source` to 1.
#[derive(Debug, Default)]
pub(crate) struct ReadContext {
    /// The line being read and the index of its first unread byte.
    line: Option<(String, usize)>,
    /// The elements opened by earlier reads, or by this one while it
    /// searches them, and not yet closed.
    open: Vec<OpenElement>,
    /// What the document holds outside its elements.
    document: Document,
}

/// What a document read so far holds outside its elements, as far as the
/// rules for declarations and root elements need to know.
// C: the `root`, `prolog` (with its `dtdec`) and `epilog` of the
// XmlDocument that xmlchan.c keeps as `readcontext`.
#[derive(Debug, Default, PartialEq)]
struct Document {
    /// Whether an element read from the document's top level is still in
    /// it although it is closed: a wrapper from inside which an element was
    /// returned.
    /// An open top-level element is in it too, as `open[0]`; a top-level
    /// element that is returned, or that is closed with nothing returned
    /// from inside it, is taken out.
    // C: xmlchan.c `Remove` detaches a returned root (xml.c:2741), and
    // xml.c:7071 deletes an element searched without result.
    root_kept: bool,
    /// Whether the prologue holds anything: white space, a comment, a
    /// processing instruction or a declaration.
    prolog: bool,
    /// Whether the prologue holds a document type declaration.
    doctype: bool,
    /// Whether anything has been added after the root element.
    epilogue: bool,
}

impl Document {
    /// Record an item outside every element (white space, a comment or a
    /// processing instruction), in the prologue or, with a root element in
    /// the document, the epilogue.
    // C: xml.c `AddContent` (:360-400), with `where` 3 when there is a
    // root (xml.c:6327, :6752, :6892).
    fn add_misc_item(&mut self) {
        if self.root_kept {
            self.epilogue = true;
        } else {
            self.prolog = true;
        }
    }
}

impl ReadContext {
    /// End the document being read: forget the open elements and what the
    /// document holds outside them, keeping the rest of the source line for
    /// the next read.
    // C: xmlchan.c `ReadXmlText` (:7860) and `Read` (:7125) annul
    // `readcontext`; `GetNextChar`'s buffer outlives it.
    pub(crate) fn discard_document(&mut self) {
        self.open.clear();
        self.document = Document::default();
    }
}

impl Clone for ReadContext {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// An element whose start tag has been read and whose end tag has not, and
/// which is not being returned.
#[derive(Debug, Clone)]
pub(crate) struct OpenElement {
    /// The local name.
    pub name: String,
    /// The namespace prefix of the name, if it has one.
    pub prefix: Option<String>,
    /// The namespaces the element declares, as in
    /// [`XmlElement::declarations`].
    pub declarations: Vec<(Option<String>, String)>,
    /// The attributes, as in [`XmlElement::attrs`].
    pub attrs: Vec<(String, String)>,
}

impl OpenElement {
    /// The start tag, as an error message quotes it.
    ///
    /// The tag is always in the empty-element form, since the content of an
    /// element that is not being returned is not kept.
    // C: xml.c `ReadContent` adds nothing to an element that is not wanted,
    // so `astXmlGetTag( parent, 1 )` finds no items and closes the tag
    // with "/>".
    fn tag(&self) -> String {
        tag_text(
            self.prefix.as_deref(),
            &self.name,
            &self.declarations,
            &self.attrs,
            true,
        )
    }
}

/// The text of an element's start tag, as an error message quotes it:
/// `<name/>` when `empty`, `<name>` otherwise, with the default namespace
/// declaration, then the prefixed ones, then the attributes, each in
/// document order, their values escaped.
// C: xml.c `FormatTag` (:4164), with `opening` set.
pub(crate) fn tag_text(
    prefix: Option<&str>,
    name: &str,
    declarations: &[(Option<String>, String)],
    attrs: &[(String, String)],
    empty: bool,
) -> String {
    let mut text = format!("<{}", qualified(prefix, name));
    for (_, uri) in declarations.iter().filter(|(p, _)| p.is_none()) {
        text.push_str(&format!(" xmlns=\"{uri}\""));
    }
    for (p, uri) in declarations.iter() {
        if let Some(p) = p {
            text.push_str(&format!(" xmlns:{p}=\"{uri}\""));
        }
    }
    for (key, value) in attrs {
        text.push_str(&format!(" {key}=\"{}\"", add_escapes(value)));
    }
    text.push_str(if empty { "/>" } else { ">" });
    text
}

/// `prefix:name`, or `name` when there is no prefix.
fn qualified(prefix: Option<&str>, name: &str) -> String {
    match prefix {
        Some(p) => format!("{p}:{name}"),
        None => name.to_string(),
    }
}

/// The text of the source as one stream of bytes: the unread rest of the
/// held line, then each following non-empty line, with nothing between
/// lines.
// C: xmlchan.c `GetNextChar` (:4939-5038).
struct LineChars<'a> {
    base: &'a ChannelBase,
    line: &'a mut Option<(String, usize)>,
}

impl Read for LineChars<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let available = self.fill_buf()?;
        let n = available.len().min(out.len());
        out[..n].copy_from_slice(&available[..n]);
        self.consume(n);
        Ok(n)
    }
}

impl BufRead for LineChars<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let exhausted = match self.line {
            Some((text, index)) => *index >= text.len(),
            None => true,
        };
        if exhausted {
            *self.line = None;
            while let Some(text) = self.base.read_line("XmlChan") {
                if !text.is_empty() {
                    *self.line = Some((text, 0));
                    break;
                }
            }
        }
        Ok(match self.line {
            Some((text, index)) => &text.as_bytes()[*index..],
            None => &[],
        })
    }

    fn consume(&mut self, amount: usize) {
        if let Some((_, index)) = self.line {
            *index += amount;
        }
    }
}

/// The namespace scope of an element: the declarations of the elements
/// around it, innermost first.
struct Scope<'a> {
    /// The elements being read into the returned element, outermost first.
    building: &'a [XmlElement],
    /// The elements left open, outermost first.
    open: &'a [OpenElement],
}

impl Scope<'_> {
    /// The URI `prefix` resolves to, looking first in `own`, the
    /// declarations of the element itself; `None` for a prefix that is not
    /// bound, or a default namespace that is not declared or declared
    /// blank.
    fn resolve(&self, own: &[(Option<String>, String)], prefix: Option<&str>) -> Option<String> {
        let find = |decls: &[(Option<String>, String)]| {
            decls
                .iter()
                .find(|(p, _)| p.as_deref() == prefix)
                .map(|(_, uri)| uri.clone())
        };
        let uri = find(own)
            .or_else(|| {
                self.building
                    .iter()
                    .rev()
                    .find_map(|e| find(&e.declarations))
            })
            .or_else(|| self.open.iter().rev().find_map(|e| find(&e.declarations)))?;
        // C: xml.c `DefaultURI` (:3596) takes a blank default namespace to
        // undo an enclosing one; `ResolvePrefix` (:5663) returns a blank
        // URI bound to a prefix as it is.
        if prefix.is_none() && is_blank(&uri) {
            return None;
        }
        Some(uri)
    }
}

/// An `AST__XMLWF` error with `message` after `astRead(XmlChan): `.
fn not_well_formed(message: impl std::fmt::Display) -> AstError {
    AstError::new(ErrorCode::Xmlwf, format!("astRead(XmlChan): {message}"))
}

/// An `AST__BADIN` error for markup outside every element that no element
/// is read from, `raw` being the markup as written.
// C: xml.c:7045 for an element, :6919 for a CDATA section.
fn cannot_interpret(raw: &str) -> AstError {
    AstError::new(
        ErrorCode::Badin,
        format!("astRead(XmlChan): Cannot interpret the input data: \"{raw}\"."),
    )
}

/// An `AST__BADIN` error for markup inside an element that no element is
/// read from, `raw` being the markup as written and `parent_tag` the start
/// tag of the element it is in.
// C: xml.c:6314 for character data, :7046 for an element, :6920 for a CDATA
// section, :6741 for a processing instruction and :6881 for a comment.
fn cannot_interpret_within(raw: &str, parent_tag: &str) -> AstError {
    AstError::new(
        ErrorCode::Badin,
        format!(
            "astRead(XmlChan): Cannot interpret the input data \"{raw}\" within element \
             {parent_tag}."
        ),
    )
}

/// An `AST__BADIN` error for markup that no element is read from, inside
/// the innermost of the elements `open` or outside every element.
fn cannot_interpret_in(raw: &str, open: &[OpenElement]) -> AstError {
    match open.last() {
        Some(parent) => cannot_interpret_within(raw, &parent.tag()),
        None => cannot_interpret(raw),
    }
}

/// An `AST__LDERR` error unless an element nested `depth` deep, counting
/// itself, is within [`MAX_XML_NESTING`].
// A port-only limit: C's reader builds the tree without one.
fn check_depth(depth: usize) -> AstResult<()> {
    if depth > MAX_XML_NESTING {
        return Err(AstError::new(
            ErrorCode::Lderr,
            format!(
                "astRead(XmlChan): Elements nested more than {MAX_XML_NESTING} deep cannot be read."
            ),
        ));
    }
    Ok(())
}

/// `bytes` as text; bytes that are not UTF-8 are quick-xml's encoding
/// error.
fn utf8(bytes: &[u8]) -> AstResult<String> {
    std::str::from_utf8(bytes)
        .map(str::to_string)
        .map_err(|e| not_well_formed(quick_xml::Error::from(EncodingError::from(e))))
}

/// An `AST__XMLWF` error for the end of the source inside the element whose
/// start tag is `start_tag`.
// C: xml.c:6253.
fn end_of_input(start_tag: &str) -> AstError {
    not_well_formed(format!(
        "End of XML input text reached whilst reading the content of element \
         {start_tag}."
    ))
}

/// An `AST__XMLWF` error for an end tag, `raw` as written, met with no
/// element open.
// C: xml.c:6795.
fn unmatched_end(raw: &str) -> AstError {
    not_well_formed(format!("Unmatched end tag \"{raw}\" encountered."))
}

/// An `AST__XMLWF` error for an XML declaration, `raw` as written, met
/// inside an element.
// C: xml.c:6724.
fn declaration_in_body(raw: &str) -> AstError {
    not_well_formed(format!(
        "An XML declaration \"{raw}\" was encountered within the body of the \
         document."
    ))
}

/// An `AST__XMLWF` error for a document type declaration, `raw` as
/// written, met inside an element.
// C: xml.c:6983, whose "An DOCTYPE" is kept as C writes it.
fn doctype_in_body(raw: &str) -> AstError {
    not_well_formed(format!(
        "An DOCTYPE tag \"{raw}\" was encountered within the body of the \
         document."
    ))
}

/// `text` with the five special characters of XML written as entity
/// references, and every other character, white space included, as it is.
// C: xml.c `AddEscapes`. quick-xml's own `escape` and `Attribute::from` also
// write a tab, newline or carriage return as a numeric reference.
pub(super) fn add_escapes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '&' => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
    out
}

/// Character data as written, decoded.
fn decode_text(raw: &str) -> AstResult<String> {
    unescape(raw)
        .map(|t| t.into_owned())
        .map_err(not_well_formed)
}

/// Add `event` to `pending`, the character data read and not yet decoded,
/// if it is a piece of character data, and say whether it was.
// quick-xml reports character data as `Text` events split at each entity
// reference, which it reports as a `GeneralRef` event.
fn gather_text(event: &Event<'_>, pending: &mut String) -> bool {
    match event {
        Event::Text(text) => pending.push_str(text),
        Event::GeneralRef(reference) => {
            pending.push('&');
            pending.push_str(reference);
            pending.push(';');
        }
        _ => return false,
    }
    true
}

/// Whether `text` is all white space, as C's `isspace` sees it.
// C: xml.c `astXmlAddCharData` (:975).
pub(crate) fn is_blank(text: &str) -> bool {
    text.chars()
        .all(|c| matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r'))
}

/// The element a start tag opens, its namespace resolved in `scope`, with no
/// content.
fn start_element(start: &BytesStart<'_>, scope: &Scope<'_>) -> AstResult<XmlElement> {
    let qname = start.name();
    let name = qname.local_name().as_ref().to_string();
    let prefix = qname.prefix().map(|p| p.as_ref().to_string());
    let mut declarations = Vec::new();
    let mut attrs = Vec::new();
    for attr in start.attributes() {
        let attr = attr.map_err(not_well_formed)?;
        let key: &str = attr.key.as_ref();
        // C: xml.c:6947-6956 keeps a namespace URI as written and decodes
        // only the values of attributes.
        let value = attr.value.into_owned();
        if key == "xmlns" {
            declarations.push((None, value));
        } else if let Some(p) = key.strip_prefix("xmlns:") {
            declarations.push((Some(p.to_string()), value));
        } else {
            attrs.push((key.to_string(), decode_text(&value)?));
        }
    }
    let namespace = scope.resolve(&declarations, prefix.as_deref());
    Ok(XmlElement {
        name,
        prefix,
        namespace,
        declarations,
        attrs,
        items: Vec::new(),
    })
}

/// Declare the AST namespace as the default namespace of `element`, which
/// has no namespace, so that its content inherits it.
/// An element with no prefix is then in the AST namespace; one whose prefix
/// is not bound still has no namespace.
// C: xmlchan.c `IsUsable` (:5311), through `astXmlAddURI`, for every
// element it is asked about, usable or not; `astXmlAddURI` sets only the
// default namespace, which a prefixed name does not use.
fn take_ast_namespace(element: &mut XmlElement) {
    if element.prefix.is_none() {
        element.namespace = Some(XMLNS.to_string());
    }
    match element.declarations.iter_mut().find(|(p, _)| p.is_none()) {
        Some(declaration) => declaration.1 = XMLNS.to_string(),
        None => element.declarations.push((None, XMLNS.to_string())),
    }
}

/// The next element of the source that `usable` accepts, given its local
/// name and namespace URI, with its content; `None` when the source ends
/// with no such element.
///
/// A read starts where the last read with the same `context` stopped and
/// stops at the end tag of the element it returns.
/// A read that returns no element, or fails, ends the document, so the next
/// read starts a new one.
/// With `skip` set an element `usable` refuses is searched, its content
/// asked of in turn; with `skip` clear it is an error.
///
/// # Errors
///
/// - [`ErrorCode::Badin`] for an element `usable` refuses or a CDATA
///   section, and for a comment, a processing instruction or character data
///   that is not white space inside an element left open by an earlier read,
///   with `skip` clear.
/// - [`ErrorCode::Lderr`] for an element nested more than
///   [`MAX_XML_NESTING`] deep, counting the elements open around it.
/// - [`ErrorCode::Xmlcm`] for character data that is not white space outside
///   every element, unless the source ends after it.
/// - [`ErrorCode::Xmlwf`] for text that is not well-formed XML, an end tag
///   that does not match the innermost open element, and a source that ends
///   inside an element, whether the one being returned, one being searched
///   or one left open by an earlier read.
///   It is also the error for an XML declaration anywhere but at the start
///   of the document, a document type declaration inside or after the root
///   element or after another, and a second root element: a top-level
///   element after a wrapper from inside which an element was returned.
/// - The error of a SourceFile that cannot be opened.
// C: xmlchan.c `ReadXmlText` (:7853-7860) and `Read` (:7125), which annul
// the document when no element is found or an error occurs.
pub(crate) fn read_usable_element(
    base: &ChannelBase,
    context: &mut ReadContext,
    skip: bool,
    usable: &mut dyn FnMut(&XmlElement) -> bool,
) -> AstResult<Option<XmlElement>> {
    let result = read_from_document(base, context, skip, usable);
    if !matches!(result, Ok(Some(_))) {
        context.discard_document();
    }
    result
}

/// The body of [`read_usable_element`], which leaves `context` as the read
/// stopped.
// C: xml.c `ReadContent` (:6200-7100), at the document level.
fn read_from_document(
    base: &ChannelBase,
    context: &mut ReadContext,
    skip: bool,
    usable: &mut dyn FnMut(&XmlElement) -> bool,
) -> AstResult<Option<XmlElement>> {
    let ReadContext {
        line,
        open,
        document,
    } = context;
    let mut reader = new_reader(LineChars { base, line });
    let mut buf = Vec::new();
    // Character data read but not yet acted on, still escaped.
    let mut pending = String::new();
    loop {
        buf.clear();
        let event = reader.read_event_into(&mut buf).map_err(not_well_formed)?;
        if gather_text(&event, &mut pending) {
            continue;
        }
        if !pending.is_empty() {
            // C: xml.c:6306-6320, inside an element left open by an earlier
            // read with Skip set. C tests the text before its entities are
            // replaced and adds the data the source ends in to nothing.
            if !open.is_empty() && !skip && !is_blank(&pending) && !matches!(event, Event::Eof) {
                return Err(cannot_interpret_within(
                    &pending,
                    &open.last().expect("open").tag(),
                ));
            }
            let text = decode_text(&std::mem::take(&mut pending))?;
            if open.is_empty() && !is_blank(&text) {
                // Data after the last element is dropped with the end of
                // the source.
                if matches!(event, Event::Eof) {
                    base.take_read_error()?;
                    return Ok(None);
                }
                // C: xml.c:986.
                return Err(AstError::new(
                    ErrorCode::Xmlcm,
                    format!(
                        "astXmlAddCharData(xml): Illegal attempt to add non-white \
                         character data to the prologue or epilogue of an XML \
                         document: \"{text}\"."
                    ),
                ));
            }
            if open.is_empty() {
                document.add_misc_item();
            }
        }
        match event {
            Event::Start(ref start) | Event::Empty(ref start) => {
                let is_empty = matches!(event, Event::Empty(_));
                if open.is_empty() && document.root_kept {
                    // C: xml.c:7022.
                    return Err(not_well_formed("Multiple root elements encountered."));
                }
                check_depth(open.len() + 1)?;
                let scope = Scope {
                    building: &[],
                    open,
                };
                let mut element = start_element(start, &scope)?;
                let is_usable = usable(&element);
                if element.namespace.is_none() {
                    take_ast_namespace(&mut element);
                }
                if is_usable {
                    let element = if is_empty {
                        element
                    } else {
                        read_content(&mut reader, base, open, element)?
                    };
                    if !open.is_empty() {
                        document.root_kept = true;
                    }
                    return Ok(Some(element));
                }
                if !skip {
                    return Err(cannot_interpret_in(&utf8(&buf)?, open));
                }
                if !is_empty {
                    open.push(OpenElement {
                        name: element.name,
                        prefix: element.prefix,
                        declarations: element.declarations,
                        attrs: element.attrs,
                    });
                }
            }
            Event::End(end) => {
                let end_name = end.name();
                match open.last() {
                    Some(top)
                        if qualified(top.prefix.as_deref(), &top.name) == end_name.as_ref() =>
                    {
                        open.pop();
                    }
                    Some(top) => return Err(mismatched_end(&top.tag(), &utf8(&buf)?)),
                    None => return Err(unmatched_end(&utf8(&buf)?)),
                }
            }
            Event::CData(_) => {
                if !skip {
                    return Err(cannot_interpret_in(&utf8(&buf)?, open));
                }
            }
            // C: xml.c:6723, where an open element means a root.
            Event::Decl(_) => {
                if !open.is_empty() || document.root_kept || document.prolog || document.epilogue {
                    return Err(declaration_in_body(&utf8(&buf)?));
                }
                document.prolog = true;
            }
            // C: xml.c:6981-6994. C reads `prolog->dtdec` with no prologue
            // and crashes; a document with no prologue has no document type
            // declaration.
            Event::DocType(_) => {
                if !open.is_empty() || document.root_kept {
                    return Err(doctype_in_body(&utf8(&buf)?));
                }
                if document.doctype {
                    return Err(not_well_formed("Multiple DOCTYPE tags encountered."));
                }
                document.doctype = true;
                document.prolog = true;
            }
            // C: xml.c:6752-6758 and :6892-6898, which read `prolog->dtdec`
            // in the same way.
            Event::Comment(_) | Event::PI(_) => {
                if open.is_empty() {
                    document.add_misc_item();
                } else if !skip {
                    // C: xml.c:6741 for a processing instruction, :6881
                    // for a comment.
                    return Err(cannot_interpret_in(&utf8(&buf)?, open));
                }
            }
            Event::Eof => {
                base.take_read_error()?;
                return match open.last() {
                    Some(top) => Err(end_of_input(&top.tag())),
                    None => Ok(None),
                };
            }
            Event::Text(_) | Event::GeneralRef(_) => unreachable!("gathered above"),
        }
    }
}

/// A reader of `source` that reports what is written, leaving the checks of
/// end tags to the caller.
fn new_reader(source: LineChars<'_>) -> Reader<LineChars<'_>> {
    let mut reader = Reader::from_reader(source);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    config.trim_text(false);
    config.expand_empty_elements = false;
    reader
}

/// The start tag of `element`, as [`tag_text`] gives it.
fn element_tag(element: &XmlElement, empty: bool) -> String {
    tag_text(
        element.prefix.as_deref(),
        &element.name,
        &element.declarations,
        &element.attrs,
        empty,
    )
}

/// An `AST__XMLWF` error for the element whose start tag is `start_tag`
/// closed by the end tag `raw_end`, as written.
// C: xml.c:6789.
fn mismatched_end(start_tag: &str, raw_end: &str) -> AstError {
    not_well_formed(format!(
        "Start tag \"{start_tag}\" closed by end tag \"{raw_end}\"."
    ))
}

/// Read the content of `element`, whose start tag has just been read, up to
/// its end tag, and return it with that content.
// C: xml.c `ReadContent` (:6200-7100), for a wanted element.
fn read_content(
    reader: &mut Reader<LineChars<'_>>,
    base: &ChannelBase,
    open: &[OpenElement],
    element: XmlElement,
) -> AstResult<XmlElement> {
    // The element and the descendants whose end tags are still to come,
    // outermost first.
    let mut building = vec![element];
    let mut buf = Vec::new();
    // Character data read but not yet added, still escaped.
    let mut pending = String::new();
    loop {
        buf.clear();
        let event = reader.read_event_into(&mut buf).map_err(not_well_formed)?;
        if gather_text(&event, &mut pending) {
            continue;
        }
        let parent = building.len() - 1;
        // C: xml.c:6290-6302 adds character data when the `<` after it is
        // read, so data the source ends in is never added.
        if !pending.is_empty() && !matches!(event, Event::Eof) {
            let text = decode_text(&std::mem::take(&mut pending))?;
            building[parent].items.push(XmlItem::Text(text));
        }
        let item = match event {
            Event::Start(start) => {
                check_depth(open.len() + building.len() + 1)?;
                let scope = Scope {
                    building: &building,
                    open,
                };
                let child = start_element(&start, &scope)?;
                building.push(child);
                continue;
            }
            Event::Empty(start) => {
                check_depth(open.len() + building.len() + 1)?;
                let scope = Scope {
                    building: &building,
                    open,
                };
                XmlItem::Element(start_element(&start, &scope)?)
            }
            Event::End(end) => {
                let end_name = end.name();
                let top = &building[parent];
                if qualified(top.prefix.as_deref(), &top.name) != end_name.as_ref() {
                    return Err(mismatched_end(
                        &element_tag(top, top.items.is_empty()),
                        &utf8(&buf)?,
                    ));
                }
                let done = building.pop().expect("the element being read");
                match building.last_mut() {
                    Some(parent) => {
                        parent.items.push(XmlItem::Element(done));
                        continue;
                    }
                    None => return Ok(done),
                }
            }
            Event::CData(cdata) => XmlItem::CData(cdata.to_string()),
            Event::Comment(comment) => XmlItem::Comment(comment.to_string()),
            Event::PI(pi) => XmlItem::Pi(pi.to_string()),
            Event::Decl(_) => return Err(declaration_in_body(&utf8(&buf)?)),
            Event::DocType(_) => return Err(doctype_in_body(&utf8(&buf)?)),
            Event::Eof => {
                base.take_read_error()?;
                let top = &building[parent];
                return Err(end_of_input(&element_tag(top, top.items.is_empty())));
            }
            Event::Text(_) | Event::GeneralRef(_) => unreachable!("gathered above"),
        };
        building[parent].items.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::base::ChannelBase;
    use crate::error::ErrorCode;

    /// Read with `usable` naming the usable elements, in a fresh context.
    fn read_all(
        text: &str,
        skip: bool,
        usable: &mut dyn FnMut(&XmlElement) -> bool,
    ) -> (Vec<AstResult<Option<XmlElement>>>, ReadContext) {
        let base = ChannelBase::with_string_source(text);
        let mut context = ReadContext::default();
        let mut results = Vec::new();
        loop {
            let result = read_usable_element(&base, &mut context, skip, usable);
            let done = !matches!(result, Ok(Some(_)));
            results.push(result);
            if done {
                break;
            }
        }
        (results, context)
    }

    fn names(results: &[AstResult<Option<XmlElement>>]) -> Vec<String> {
        results
            .iter()
            .map(|r| match r {
                Ok(Some(e)) => e.name.clone(),
                Ok(None) => "None".to_string(),
                Err(e) => format!("Err({:?})", e.code()),
            })
            .collect()
    }

    fn first_error(text: &str, skip: bool, usable_name: &str) -> crate::error::AstError {
        let (results, _) = read_all(text, skip, &mut |e| e.name == usable_name);
        match results.into_iter().last() {
            Some(Err(e)) => e,
            other => panic!("expected an error, got {other:?}"),
        }
    }

    /// Markup inside a wrapper left open by a read with Skip set is an error
    /// for the next read when Skip is then cleared, and is passed over when
    /// it is not.
    #[test]
    fn markup_inside_an_open_wrapper_with_skip_cleared_is_badin() {
        let within = "within element <w xmlns=\"http://www.starlink.ac.uk/ast/xml/\"/>.";
        for (markup, quoted) in [
            (" x &amp; y ", " x &amp; y "),
            ("<b/>", "<b/>"),
            ("<![CDATA[x]]>", "<![CDATA[x]]>"),
            ("<!--x-->", "<!--x-->"),
            ("<?p x?>", "<?p x?>"),
        ] {
            let text = format!("<w><a/>{markup}<a/></w>");
            let mut usable = |e: &XmlElement| e.name == "a";
            let base = ChannelBase::with_string_source(&text);
            let mut context = ReadContext::default();
            let a = read_usable_element(&base, &mut context, true, &mut usable).unwrap();
            assert_eq!(a.unwrap().name, "a");
            let e = read_usable_element(&base, &mut context, false, &mut usable).expect_err(markup);
            assert_eq!(e.code(), ErrorCode::Badin, "{markup}");
            assert_eq!(
                e.message(),
                format!("astRead(XmlChan): Cannot interpret the input data \"{quoted}\" {within}"),
            );
            let (results, _) = read_all(&text, true, &mut |e| e.name == "a");
            assert_eq!(names(&results), ["a", "a", "None"], "{markup}");
        }
        // White space is not an error.
        let base = ChannelBase::with_string_source("<w><a/> \n <a/></w>");
        let mut context = ReadContext::default();
        let mut usable = |e: &XmlElement| e.name == "a";
        let a = read_usable_element(&base, &mut context, true, &mut usable).unwrap();
        assert_eq!(a.unwrap().name, "a");
        let a = read_usable_element(&base, &mut context, false, &mut usable).unwrap();
        assert_eq!(a.unwrap().name, "a");
    }

    #[test]
    fn one_element_per_read_leaves_the_rest_of_the_line() {
        let base = ChannelBase::with_string_source("<a/><b/>");
        let mut context = ReadContext::default();
        let mut usable = |e: &XmlElement| e.name == "a" || e.name == "b";
        let a = read_usable_element(&base, &mut context, false, &mut usable).unwrap();
        assert_eq!(a.unwrap().name, "a");
        assert_eq!(context.line.as_ref().map(|(l, i)| &l[*i..]), Some("<b/>"));
        let b = read_usable_element(&base, &mut context, false, &mut usable).unwrap();
        assert_eq!(b.unwrap().name, "b");
        assert!(
            read_usable_element(&base, &mut context, false, &mut usable)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn lines_join_with_nothing_between() {
        let (results, _) = read_all("<a v=\"x\ny\"/>", false, &mut |e| e.name == "a");
        let a = results[0].as_ref().unwrap().as_ref().unwrap();
        assert_eq!(a.attrs, vec![("v".to_string(), "xy".to_string())]);
    }

    #[test]
    fn a_tag_split_across_source_lines_is_one_tag() {
        let (results, _) = read_all("<Fra\nme/>", false, &mut |e| e.name == "Frame");
        assert_eq!(names(&results), ["Frame", "None"]);
    }

    #[test]
    fn empty_lines_are_skipped() {
        let (results, _) = read_all("\n\n<a\n\n/>\n\n", false, &mut |e| e.name == "a");
        assert_eq!(names(&results), ["a", "None"]);
    }

    #[test]
    fn a_wrapper_opened_in_one_read_closes_in_the_next() {
        let (results, context) = read_all("<w xmlns:p=\"u\"><p:a/><p:a/></w>", true, &mut |e| {
            e.name == "a" && e.namespace.as_deref() == Some("u")
        });
        assert_eq!(names(&results), ["a", "a", "None"]);
        for r in &results[..2] {
            let a = r.as_ref().unwrap().as_ref().unwrap();
            assert_eq!(a.namespace.as_deref(), Some("u"));
            assert_eq!(a.prefix.as_deref(), Some("p"));
        }
        assert!(context.open.is_empty());
    }

    #[test]
    fn an_unusable_element_at_skip_zero_is_badin() {
        let e = first_error(
            "<foo/><Frame><_attribute name=\"Naxes\" value=\"1\"/></Frame>",
            false,
            "Frame",
        );
        assert_eq!(e.code(), ErrorCode::Badin);
        assert_eq!(
            e.message(),
            "astRead(XmlChan): Cannot interpret the input data: \"<foo/>\"."
        );
        let e = first_error(
            "<stc:Foo xmlns:stc=\"http://www.ivoa.net/xml/STC/stc-v1.30.xsd\"/><Frame/>",
            false,
            "Frame",
        );
        assert_eq!(e.code(), ErrorCode::Badin);
        assert_eq!(
            e.message(),
            "astRead(XmlChan): Cannot interpret the input data: \
             \"<stc:Foo xmlns:stc=\"http://www.ivoa.net/xml/STC/stc-v1.30.xsd\"/>\"."
        );
        // With Skip set the same document gives its Frame.
        let (results, _) = read_all("<foo/><Frame/>", true, &mut |e| e.name == "Frame");
        assert_eq!(names(&results), ["Frame", "None"]);
    }

    #[test]
    fn text_before_an_element_is_xmlcm_at_both_skips() {
        for skip in [false, true] {
            let e = first_error(
                "hello<Frame><_attribute name=\"Naxes\" value=\"1\"/></Frame>",
                skip,
                "Frame",
            );
            assert_eq!(e.code(), ErrorCode::Xmlcm);
            assert_eq!(
                e.message(),
                "astXmlAddCharData(xml): Illegal attempt to add non-white character data \
                 to the prologue or epilogue of an XML document: \"hello\"."
            );
        }
    }

    #[test]
    fn text_at_the_end_of_the_source_is_dropped() {
        let (results, _) = read_all("<a/>junk", false, &mut |e| e.name == "a");
        assert_eq!(names(&results), ["a", "None"]);
    }

    #[test]
    fn cdata_before_an_element_is_badin_at_skip_zero_and_passes_at_skip_one() {
        let text = "<![CDATA[x]]><Frame><_attribute name=\"Naxes\" value=\"1\"/></Frame>";
        let e = first_error(text, false, "Frame");
        assert_eq!(e.code(), ErrorCode::Badin);
        assert_eq!(
            e.message(),
            "astRead(XmlChan): Cannot interpret the input data: \"<![CDATA[x]]>\"."
        );
        let (results, _) = read_all(text, true, &mut |e| e.name == "Frame");
        assert_eq!(names(&results), ["Frame", "None"]);
        let frame = results[0].as_ref().unwrap().as_ref().unwrap();
        // A usable element with no namespace takes the AST namespace.
        assert_eq!(frame.namespace.as_deref(), Some(super::super::XMLNS));
        assert_eq!(
            frame.declarations,
            vec![(None, super::super::XMLNS.to_string())]
        );
        match &frame.items[..] {
            [XmlItem::Element(attr)] => {
                assert_eq!(attr.name, "_attribute");
                assert_eq!(attr.namespace.as_deref(), Some(super::super::XMLNS));
                assert_eq!(
                    attr.attrs,
                    vec![
                        ("name".to_string(), "Naxes".to_string()),
                        ("value".to_string(), "1".to_string())
                    ]
                );
            }
            other => panic!("unexpected items {other:?}"),
        }
    }

    #[test]
    fn a_declaration_and_doctype_before_the_element_pass_at_skip_zero() {
        let (results, _) = read_all(
            "<?xml version=\"1.0\"?><!DOCTYPE a><!--c--><?pi x?><a/>",
            false,
            &mut |e| e.name == "a",
        );
        assert_eq!(names(&results), ["a", "None"]);
    }

    #[test]
    fn malformed_markup_is_xmlwf() {
        for text in ["<a", "<a></b>"] {
            let e = first_error(text, false, "a");
            assert_eq!(e.code(), ErrorCode::Xmlwf, "{text}");
            assert!(e.message().starts_with("astRead(XmlChan): "), "{text}");
        }
        // The usable element has taken the AST namespace, and has no content.
        assert_eq!(
            first_error("<a></b>", false, "a").message(),
            "astRead(XmlChan): Start tag \"<a xmlns=\"http://www.starlink.ac.uk/ast/xml/\"/>\" \
             closed by end tag \"</b>\"."
        );
    }

    #[test]
    fn text_split_at_references_is_one_decoded_item() {
        let (results, _) = read_all("<a> x &amp;\n&#65;&lt; </a>", false, &mut |e| e.name == "a");
        let a = results[0].as_ref().unwrap().as_ref().unwrap();
        assert_eq!(a.items, vec![XmlItem::Text(" x &A< ".to_string())]);
    }

    #[test]
    fn end_of_input_inside_an_open_element_is_xmlwf() {
        let expected = "astRead(XmlChan): End of XML input text reached whilst reading the \
                        content of element <w xmlns=\"http://www.starlink.ac.uk/ast/xml/\"/>.";
        // Left open by the read that returned `a`.
        let (results, _) = read_all("<w><a/>", true, &mut |e| e.name == "a");
        assert_eq!(names(&results), ["a", "Err(Xmlwf)"]);
        let Err(e) = &results[1] else { unreachable!() };
        assert_eq!(e.message(), expected);
        // Being searched by the read that meets the end.
        let e = first_error("<w><b/>", true, "a");
        assert_eq!(e.code(), ErrorCode::Xmlwf);
        assert_eq!(e.message(), expected);
        // The attributes are quoted with the tag.
        assert_eq!(
            first_error("<w x=\"1\"><b/>", true, "a").message(),
            "astRead(XmlChan): End of XML input text reached whilst reading the content \
             of element <w xmlns=\"http://www.starlink.ac.uk/ast/xml/\" x=\"1\"/>."
        );
    }

    #[test]
    fn markup_errors_quote_the_markup_as_written() {
        let cases = [
            (
                "<w><!DOCTYPE  a  [ <!ENTITY x 'y'> ] ></w><Frame/>",
                true,
                "astRead(XmlChan): An DOCTYPE tag \"<!DOCTYPE  a  [ <!ENTITY x 'y'> ] >\" \
                 was encountered within the body of the document.",
            ),
            (
                "<Frame><!DOCTYPE  a ></Frame>",
                false,
                "astRead(XmlChan): An DOCTYPE tag \"<!DOCTYPE  a >\" was encountered \
                 within the body of the document.",
            ),
            (
                "<w><?xml version=\"1.0\" ?></w><Frame/>",
                true,
                "astRead(XmlChan): An XML declaration \"<?xml version=\"1.0\" ?>\" was \
                 encountered within the body of the document.",
            ),
            (
                "<w></b>",
                true,
                "astRead(XmlChan): Start tag \"<w xmlns=\"http://www.starlink.ac.uk/ast/xml/\"/>\" \
                 closed by end tag \"</b>\".",
            ),
            (
                "</b>",
                true,
                "astRead(XmlChan): Unmatched end tag \"</b>\" encountered.",
            ),
        ];
        for (text, skip, message) in cases {
            let e = first_error(text, skip, "Frame");
            assert_eq!(e.code(), ErrorCode::Xmlwf, "{text}");
            assert_eq!(e.message(), message, "{text}");
        }
    }

    /// The outcome of each read of `text` with Frame and UnitMap usable, and
    /// the message of the error that ends them, if any.
    fn read_objects(text: &str, skip: bool) -> (Vec<String>, Option<String>) {
        let (results, context) = read_all(text, skip, &mut |e| {
            e.name == "Frame" || e.name == "UnitMap"
        });
        // A read that gives no element ends the document.
        assert!(context.open.is_empty(), "{text}");
        let message = match results.last() {
            Some(Err(e)) => Some(e.message().to_string()),
            _ => None,
        };
        (names(&results), message)
    }

    const MULTIPLE_ROOTS: &str = "astRead(XmlChan): Multiple root elements encountered.";
    const MULTIPLE_DOCTYPES: &str = "astRead(XmlChan): Multiple DOCTYPE tags encountered.";
    const DECLARATION_IN_BODY: &str = "astRead(XmlChan): An XML declaration \
         \"<?xml version=\"1.0\"?>\" was encountered within the body of the document.";

    #[test]
    fn a_second_root_element_is_xmlwf() {
        // A wrapper from inside which an element was returned stays the root.
        for text in [
            "<w><Frame></Frame></w><UnitMap></UnitMap>",
            "<w><Frame></Frame></w><v><UnitMap></UnitMap></v>",
            "<w><Frame/></w><UnitMap/>",
        ] {
            assert_eq!(
                read_objects(text, true),
                (
                    vec!["Frame".to_string(), "Err(Xmlwf)".to_string()],
                    Some(MULTIPLE_ROOTS.to_string())
                ),
                "{text}"
            );
        }
        // A returned top-level element, or a wrapper searched without
        // result, leaves the document.
        for (text, skip, expected) in [
            (
                "<Frame/><UnitMap/>",
                false,
                &["Frame", "UnitMap", "None"][..],
            ),
            (
                "<Frame></Frame><UnitMap></UnitMap>",
                false,
                &["Frame", "UnitMap", "None"],
            ),
            ("<w><b/></w><Frame/>", true, &["Frame", "None"]),
        ] {
            assert_eq!(
                read_objects(text, skip),
                (expected.iter().map(|n| n.to_string()).collect(), None),
                "{text}"
            );
        }
    }

    #[test]
    fn a_document_type_declaration_follows_the_prologue_rules() {
        for (text, skip, expected, message) in [
            (
                "<?xml version=\"1.0\"?><!DOCTYPE x><!DOCTYPE y><Frame/>",
                false,
                &["Err(Xmlwf)"][..],
                Some(MULTIPLE_DOCTYPES.to_string()),
            ),
            (
                "<?xml version=\"1.0\"?><!DOCTYPE x><Frame/><!DOCTYPE y><UnitMap/>",
                false,
                &["Frame", "Err(Xmlwf)"],
                Some(MULTIPLE_DOCTYPES.to_string()),
            ),
            (
                "<?xml version=\"1.0\"?><Frame/><!DOCTYPE x><UnitMap/>",
                false,
                &["Frame", "UnitMap", "None"],
                None,
            ),
            (
                "<w><Frame></Frame></w><!DOCTYPE x>",
                true,
                &["Frame", "Err(Xmlwf)"],
                Some(
                    "astRead(XmlChan): An DOCTYPE tag \"<!DOCTYPE x>\" was encountered \
                     within the body of the document."
                        .to_string(),
                ),
            ),
            (
                "<?xml version=\"1.0\"?><w><b></b></w><!DOCTYPE x><Frame/>",
                true,
                &["Frame", "None"],
                None,
            ),
            // C crashes on these, reading the document type of a prologue
            // that does not exist.
            ("<!DOCTYPE x><Frame/>", false, &["Frame", "None"], None),
            ("<!--c--><Frame/>", false, &["Frame", "None"], None),
        ] {
            let expected = expected.iter().map(|n| n.to_string()).collect();
            assert_eq!(read_objects(text, skip), (expected, message), "{text}");
        }
    }

    #[test]
    fn an_xml_declaration_must_start_the_document() {
        for (text, skip, expected, refused) in [
            (
                "<?xml version=\"1.0\"?><Frame/><?xml version=\"1.0\"?><UnitMap/>",
                false,
                &["Frame", "Err(Xmlwf)"][..],
                true,
            ),
            (
                "<Frame/><?xml version=\"1.0\"?><UnitMap/>",
                false,
                &["Frame", "UnitMap", "None"],
                false,
            ),
            (
                "<Frame/> <?xml version=\"1.0\"?><UnitMap/>",
                false,
                &["Frame", "Err(Xmlwf)"],
                true,
            ),
            (
                "<?xml version=\"1.0\"?><?xml version=\"1.0\"?><Frame/>",
                false,
                &["Err(Xmlwf)"],
                true,
            ),
            (
                " <?xml version=\"1.0\"?><Frame/>",
                false,
                &["Err(Xmlwf)"],
                true,
            ),
            (
                "<w><Frame></Frame></w><?xml version=\"1.0\"?>",
                true,
                &["Frame", "Err(Xmlwf)"],
                true,
            ),
            (
                "<?xml version=\"1.0\"?><w></w><?xml version=\"1.0\"?><Frame/>",
                true,
                &["Err(Xmlwf)"],
                true,
            ),
            (
                "<?xml version=\"1.0\"?><!--c--><?pi x?><Frame/><!--d--><UnitMap/>",
                false,
                &["Frame", "UnitMap", "None"],
                false,
            ),
            // C crashes on this one, adding the comment to a prologue that
            // does not exist.
            (
                "<!--c--><?xml version=\"1.0\"?><Frame/>",
                false,
                &["Err(Xmlwf)"],
                true,
            ),
        ] {
            let expected = expected.iter().map(|n| n.to_string()).collect();
            let message = refused.then(|| DECLARATION_IN_BODY.to_string());
            assert_eq!(read_objects(text, skip), (expected, message), "{text}");
        }
    }

    #[test]
    fn data_the_source_ends_in_is_not_content() {
        // The tag is that of an element with no content.
        for text in ["<Frame>abc", "<Frame> "] {
            let e = first_error(text, false, "Frame");
            assert_eq!(e.code(), ErrorCode::Xmlwf, "{text:?}");
            assert_eq!(
                e.message(),
                "astRead(XmlChan): End of XML input text reached whilst reading the \
                 content of element <Frame xmlns=\"http://www.starlink.ac.uk/ast/xml/\"/>.",
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_discarded_document_keeps_the_rest_of_the_line() {
        // A failed read discards the document; the next read goes on along
        // the line.
        let base = ChannelBase::with_string_source("<a/><b/>");
        let mut context = ReadContext::default();
        let mut usable = |e: &XmlElement| e.name == "b";
        assert!(read_usable_element(&base, &mut context, false, &mut usable).is_err());
        let b = read_usable_element(&base, &mut context, false, &mut usable).unwrap();
        assert_eq!(b.unwrap().name, "b");
        // So does an explicit discard after a read that leaves elements open.
        let base = ChannelBase::with_string_source("<w><a/><b/></w>");
        let mut context = ReadContext::default();
        let mut usable = |e: &XmlElement| e.name == "a" || e.name == "b";
        let a = read_usable_element(&base, &mut context, true, &mut usable).unwrap();
        assert_eq!(a.unwrap().name, "a");
        context.discard_document();
        assert!(context.open.is_empty());
        assert_eq!(context.document, Document::default());
        let b = read_usable_element(&base, &mut context, true, &mut usable).unwrap();
        assert_eq!(b.unwrap().name, "b");
    }

    #[test]
    fn namespace_uris_are_kept_as_written() {
        let e = first_error("<w xmlns=\"a'b\"><b/>", true, "a");
        assert_eq!(
            e.message(),
            "astRead(XmlChan): End of XML input text reached whilst reading the content \
             of element <w xmlns=\"a'b\"/>."
        );
        let e = first_error("<w xmlns:p=\"a&amp;b\"><p:b>", true, "a");
        assert_eq!(
            e.message(),
            "astRead(XmlChan): End of XML input text reached whilst reading the content \
             of element <p:b/>."
        );
    }

    /// The test a Channel reading AST Objects makes: the element is in the
    /// AST namespace or in none.
    fn ast_usable(elem: &XmlElement) -> bool {
        elem.name == "Frame"
            && elem
                .namespace
                .as_deref()
                .is_none_or(|ns| ns == super::super::XMLNS)
    }

    #[test]
    fn a_prefix_bound_to_a_blank_uri_is_a_namespace() {
        // `p` names the namespace "", so `p:Frame` is not usable, and no AST
        // namespace is given to `p:b`.
        let (results, _) = read_all("<w xmlns:p=\"\"><p:Frame/></w>", true, &mut ast_usable);
        assert_eq!(names(&results), ["None"]);
        let e = first_error("<w xmlns:p=\"\"><p:b>", true, "Frame");
        assert_eq!(
            e.message(),
            "astRead(XmlChan): End of XML input text reached whilst reading the content \
             of element <p:b/>."
        );
        // A blank default namespace is no namespace.
        let (results, _) = read_all("<w xmlns=\"\"><Frame></Frame></w>", true, &mut ast_usable);
        assert_eq!(names(&results), ["Frame", "None"]);
    }

    #[test]
    fn an_unbound_prefix_keeps_no_namespace() {
        let mut seen = Vec::new();
        let (results, _) = read_all("<p:Frame></p:Frame>", false, &mut |e| {
            seen.push(e.namespace.clone());
            ast_usable(e)
        });
        assert_eq!(names(&results), ["Frame", "None"]);
        assert_eq!(seen, [None]);
        let frame = results[0].as_ref().unwrap().as_ref().unwrap();
        assert_eq!(frame.prefix.as_deref(), Some("p"));
        assert_eq!(frame.namespace, None);
        assert_eq!(
            frame.declarations,
            vec![(None, super::super::XMLNS.to_string())]
        );
        // The AST default namespace is still declared on it.
        let e = first_error("<p:b>", true, "Frame");
        assert_eq!(
            e.message(),
            "astRead(XmlChan): End of XML input text reached whilst reading the content \
             of element <p:b xmlns=\"http://www.starlink.ac.uk/ast/xml/\"/>."
        );
    }

    #[test]
    fn a_clone_of_the_context_is_empty() {
        let base = ChannelBase::with_string_source("<w><a/><a/></w>");
        let mut context = ReadContext::default();
        let a = read_usable_element(&base, &mut context, true, &mut |e| e.name == "a").unwrap();
        assert!(a.is_some());
        assert!(context.line.is_some());
        assert_eq!(context.open.len(), 1);
        assert!(context.document.root_kept);
        let copy = context.clone();
        assert!(copy.line.is_none());
        assert!(copy.open.is_empty());
        assert_eq!(copy.document, Document::default());
    }
}
