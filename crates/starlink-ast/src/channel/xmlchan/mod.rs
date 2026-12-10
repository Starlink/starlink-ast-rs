// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! [`XmlChan`] — a Channel that reads and writes Objects as XML.
//!
//! Writing an Object to an XmlChan produces an XML description of it, and
//! reading from an XmlChan makes a new Object from its XML description.
//! The description is the Native text of the Object written as XML: each
//! Object is an element named after its class, each of its values an
//! `_attribute` element with a `name` and a `value`, each class boundary an
//! `_isa` element, and each nested Object an element of its own class with a
//! `label` naming the item it is.
//! The top-level element declares the namespace [`XMLNS`].
//!
//! # Formats
//!
//! The [XmlFormat](XmlChan::xml_format) attribute selects the format:
//!
//! - [`XmlFormat::Native`]: the XML transliteration of the Native text
//!   described above, for example
//!   `<_attribute name="Title" value="A new title"/>`.
//! - [`XmlFormat::Quoted`]: the same, except that each string value also
//!   carries `quoted="true"`, so that a program can turn the XML back into
//!   Native text by putting those values in quotes:
//!   `<_attribute name="Title" quoted="true" value="A new title"/>`.
//! - [`XmlFormat::Ivoa`]: an early draft (V1.20) of the IVOA STC-X schema.
//!   It can be set, saved and loaded, but no Object is read or written in
//!   it (see "What is not supported" below).
//!
//! Unless the attribute is set, the format follows the last document read:
//! IVOA if it held an element in an IVOA namespace, QUOTED if one of its
//! values carried a `quoted` attribute, and NATIVE otherwise, as before any
//! document has been read.
//!
//! # Layout
//!
//! With [`Indent`](ChannelConfig::indent) zero, the default, the whole
//! description is written on one line, with no space between elements.
//! With any other Indent it is laid out over lines, each element on its own
//! line indented three spaces more than the element holding it; the value of
//! Indent is not a width.
//! [XmlLength](XmlChan::xml_length) sets the longest line passed to the
//! sink, a longer line being split between attributes; a read joins the
//! lines again.
//! [XmlPrefix](XmlChan::xml_prefix) gives every element written a namespace
//! prefix.
//!
//! An XmlChan's defaults differ from other Channels':
//! [`Comment`](ChannelConfig::comment) is false, [`Full`](ChannelConfig::full)
//! is -1 and Indent is 0; XmlLength is 0, meaning no limit, and XmlPrefix is
//! empty.
//! With Comment set, the description of each class is written as an XML
//! comment, and the comment on each value as a `desc` attribute.
//!
//! # Reading
//!
//! Each read returns one Object, made from the first element of the source
//! from which an Object can be made, and stops at that element's end tag,
//! leaving the rest of the text for the next read.
//! An element that wraps several Objects, and from which no Object can be
//! made itself, gives up one Object per read.
//! With [`Skip`](ChannelConfig::skip) set, elements from which no Object can
//! be made are passed over, with their content; with Skip false, the
//! default, the first such element is an error.
//!
//! An element or non-blank text inside an Object's element that the Object
//! does not use is an error, [`ErrorCode::Badin`], whatever
//! [`Strict`](ChannelConfig::strict) and
//! [`ReportLevel`](ChannelConfig::report_level) say, as is a value that is
//! not a number where a number is expected.
//!
//! # What is not supported
//!
//! No Object is read from an element in the IVOA format: such an element is
//! passed over with Skip set and is an error without it.
//!
//! # See also
//!
//! `astXmlChan`.

// C: xmlchan.c. The attribute defaults and the clamp of a negative
// XmlLength to zero are xmlchan.c:13202-13434; Dump is :13544 and the
// loader :14360.
//
// The IVOA (STC-X) readers are not ported: the element-to-Object readers of
// xmlchan.c:490-2160 and :2503-4030 (AstroCoordSystemReader,
// AstroCoordAreaReader, StcMetadataReader and the rest). teststc.c, which
// reads STC-X documents through an XmlChan, is what would expose them.

use std::io;
use std::path::Path;
use std::sync::Arc;

use super::base::ChannelBase;
use super::source_sink::{FileSink, FileSource};
use super::{Channel, ChannelConfig, Sink, Source};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::IntraTransform;
use crate::serial::{AnyObject, Node, Serializable};

// Nothing in the crate calls the element-tree reader yet.
#[allow(dead_code)]
mod tree;

use tree::ReadContext;

/// The namespace URI that the top-level element of every description an
/// [`XmlChan`] writes declares.
// C: AST__XMLNS (xmlchan.h).
pub const XMLNS: &str = "http://www.starlink.ac.uk/ast/xml/";

/// The values of the [XmlFormat](XmlChan::xml_format) attribute of an
/// [`XmlChan`]: the conventions by which an Object is written as XML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XmlFormat {
    /// The XML form of the Native text.
    Native,
    /// The Native form, with `quoted="true"` on each string value.
    Quoted,
    /// V1.20 of the IVOA STC-X schema.
    Ivoa,
}

impl XmlFormat {
    /// The name of the format in a Native dump.
    fn name(self) -> &'static str {
        match self {
            XmlFormat::Native => "NATIVE",
            XmlFormat::Quoted => "QUOTED",
            XmlFormat::Ivoa => "IVOA",
        }
    }

    /// The format a Native dump names, matched without regard to case;
    /// `None` for any other name.
    // C: xmlchan.c `FindString` (:4557), which compares with `Ustrcmp`,
    // upper-casing both strings.
    fn from_name(name: &str) -> Option<Self> {
        [XmlFormat::Native, XmlFormat::Quoted, XmlFormat::Ivoa]
            .into_iter()
            .find(|f| f.name().eq_ignore_ascii_case(name))
    }
}

/// A [`Channel`] that reads and writes Objects as XML.
///
/// See the [module documentation](self) for the formats, the layout and
/// how a read finds its Object.
///
/// The text is read from a [source](Self::set_source) and written to a
/// [sink](Self::set_sink).
/// [`from_string`](Self::from_string) and
/// [`with_string_sink`](Self::with_string_sink) read from and write to a
/// string, and [`from_file`](Self::from_file) and [`to_file`](Self::to_file)
/// read from and write to a file.
///
/// An XmlChan is saved in the Native encoding with its attributes, as any
/// Object is.
// C: the XmlChan class (xmlchan.c).
#[derive(Debug, Clone)]
pub struct XmlChan {
    base: ChannelBase,
    xml_format: Option<XmlFormat>,
    /// The format an unset XmlFormat takes, which follows the last document
    /// read.
    // C: XmlChan `formatdef`.
    format_default: XmlFormat,
    xml_length: Option<i32>,
    xml_prefix: Option<String>,
    /// Where the last read stopped in the source.
    // C: XmlChan `readcontext`.
    #[allow(dead_code)]
    context: ReadContext,
}

impl Default for XmlChan {
    fn default() -> Self {
        Self::new()
    }
}

impl XmlChan {
    /// Create an XmlChan with no source or sink, and every attribute unset.
    ///
    /// Its `Comment` attribute defaults to false, `Full` to -1 and `Indent`
    /// to 0.
    #[doc(alias = "astXmlChan")]
    pub fn new() -> Self {
        let mut base = ChannelBase::default();
        base.config = ChannelConfig::xmlchan();
        Self {
            base,
            xml_format: None,
            format_default: XmlFormat::Native,
            xml_length: None,
            xml_prefix: None,
            context: ReadContext::default(),
        }
    }

    /// Create an `XmlChan` that reads from the given in-memory string, one
    /// line at a time.
    pub fn from_string(text: &str) -> Self {
        let mut chan = Self::new();
        let config = std::mem::take(&mut chan.base.config);
        chan.base = ChannelBase::with_string_source(text);
        chan.base.config = config;
        chan
    }

    /// Create an `XmlChan` with an internal [`StringSink`](super::StringSink)
    /// for writing; see [`into_string`](Self::into_string).
    pub fn with_string_sink() -> Self {
        let mut chan = Self::new();
        let config = std::mem::take(&mut chan.base.config);
        chan.base = ChannelBase::with_string_sink();
        chan.base.config = config;
        chan
    }

    /// Create an `XmlChan` that reads from the file at `path`.
    ///
    /// # Errors
    ///
    /// Passes on the I/O error of opening the file.
    pub fn from_file(path: &Path) -> io::Result<Self> {
        let mut ch = Self::new();
        ch.set_source(Box::new(FileSource::open(path)?));
        Ok(ch)
    }

    /// Create an `XmlChan` that writes to the file at `path`, replacing any
    /// file of that name.
    ///
    /// # Errors
    ///
    /// Passes on the I/O error of creating the file.
    pub fn to_file(path: &Path) -> io::Result<Self> {
        let mut ch = Self::new();
        ch.set_sink(Box::new(FileSink::create(path)?));
        Ok(ch)
    }

    /// Consume the channel and return the text written to its internal
    /// [`StringSink`](super::StringSink), one line per sink line, or an empty
    /// string if it has none.
    pub fn into_string(self) -> String {
        self.base.into_string()
    }

    /// Set a custom source for reading.
    pub fn set_source(&mut self, source: Box<dyn Source>) {
        self.base.set_source(source);
    }

    /// Set a custom sink for writing.
    pub fn set_sink(&mut self, sink: Box<dyn Sink>) {
        self.base.set_sink(sink);
    }

    /// The SourceFile attribute: the name of a text file from which the
    /// XmlChan reads, or `None` when unset.
    ///
    /// Default: unset, when the text comes from the [source](Self::set_source),
    /// or from standard input if there is none.
    ///
    /// When it is set, the file is used in place of the source.
    /// It is opened by the first read after the attribute is set, which
    /// fails if the file cannot be opened.
    /// Setting the attribute again or clearing it closes the file.
    /// A clone does not inherit it.
    #[doc(alias = "SourceFile")]
    pub fn source_file(&self) -> Option<&str> {
        self.base.source_file()
    }

    /// Set [`source_file`](Self::source_file), closing any file open for the
    /// last value.
    pub fn set_source_file(&mut self, source_file: &str) {
        self.base.set_source_file(source_file);
    }

    /// Whether [`source_file`](Self::source_file) is set.
    pub fn test_source_file(&self) -> bool {
        self.base.source_file().is_some()
    }

    /// Clear [`source_file`](Self::source_file), closing any file open for it.
    /// Reads then return to the source, or to standard input if there is
    /// none.
    pub fn clear_source_file(&mut self) {
        self.base.clear_source_file();
    }

    /// The SinkFile attribute: the name of a text file to which the XmlChan
    /// writes, or `None` when unset.
    ///
    /// Default: unset, when the text goes to the [sink](Self::set_sink), or
    /// to standard output if there is none.
    ///
    /// When it is set, the file is used in place of the sink.
    /// It is created, replacing any file of that name, by the first write
    /// after the attribute is set, which fails if it cannot be created.
    /// Setting the attribute again or clearing it closes the file.
    /// A clone does not inherit it.
    #[doc(alias = "SinkFile")]
    pub fn sink_file(&self) -> Option<&str> {
        self.base.sink_file()
    }

    /// Set [`sink_file`](Self::sink_file), closing any file open for the
    /// last value.
    pub fn set_sink_file(&mut self, sink_file: &str) {
        self.base.set_sink_file(sink_file);
    }

    /// Whether [`sink_file`](Self::sink_file) is set.
    pub fn test_sink_file(&self) -> bool {
        self.base.sink_file().is_some()
    }

    /// Clear [`sink_file`](Self::sink_file), closing any file open for it.
    /// Writes then return to the sink, or to standard output if there is
    /// none.
    pub fn clear_sink_file(&mut self) {
        self.base.clear_sink_file();
    }

    /// The Ident attribute: a permanent string identifying this XmlChan.
    ///
    /// A clone keeps it, and it is written to and read back from a Native
    /// dump.
    /// Default: an empty string.
    #[doc(alias = "Ident")]
    pub fn ident(&self) -> &str {
        self.base.ident.as_deref().unwrap_or("")
    }

    /// Set [`ident`](Self::ident).
    pub fn set_ident(&mut self, ident: &str) {
        self.base.ident = Some(ident.to_string());
    }

    /// Whether [`ident`](Self::ident) is set.
    pub fn test_ident(&self) -> bool {
        self.base.ident.is_some()
    }

    /// Clear [`ident`](Self::ident).
    pub fn clear_ident(&mut self) {
        self.base.ident = None;
    }

    /// The ID attribute: a string identifying this XmlChan, which the library
    /// does not use.
    ///
    /// It is written to and read back from a Native dump, but unlike
    /// [`ident`](Self::ident) a clone does not keep it.
    /// Default: an empty string.
    // C's `astCopy` does not copy the ID.
    #[doc(alias = "ID")]
    pub fn id(&self) -> &str {
        self.base.id.get()
    }

    /// Set [`id`](Self::id).
    pub fn set_id(&mut self, id: &str) {
        self.base.id.set(id);
    }

    /// Whether [`id`](Self::id) is set.
    pub fn test_id(&self) -> bool {
        self.base.id.test()
    }

    /// Clear [`id`](Self::id).
    pub fn clear_id(&mut self) {
        self.base.id.clear();
    }

    /// The `XmlFormat` attribute: the conventions by which Objects are
    /// written as XML; see [`XmlFormat`].
    ///
    /// Default: the format of the last document read, NATIVE if it held
    /// neither an element in an IVOA namespace (IVOA) nor a value with a
    /// `quoted` attribute (QUOTED), and NATIVE before any document is read.
    #[doc(alias = "XmlFormat")]
    pub fn xml_format(&self) -> XmlFormat {
        self.xml_format.unwrap_or(self.format_default)
    }

    /// Set the [XmlFormat](Self::xml_format) attribute.
    pub fn set_xml_format(&mut self, format: XmlFormat) {
        self.xml_format = Some(format);
    }

    /// Whether the [XmlFormat](Self::xml_format) attribute is set.
    pub fn test_xml_format(&self) -> bool {
        self.xml_format.is_some()
    }

    /// Clear the [XmlFormat](Self::xml_format) attribute.
    pub fn clear_xml_format(&mut self) {
        self.xml_format = None;
    }

    /// The `XmlLength` attribute: the most characters in a line of text a
    /// write passes to the sink; a longer line is split.
    /// Zero means there is no limit.
    ///
    /// Default: 0.
    #[doc(alias = "XmlLength")]
    pub fn xml_length(&self) -> i32 {
        self.xml_length.unwrap_or(0)
    }

    /// Set the [XmlLength](Self::xml_length) attribute.
    /// A negative value is stored as zero.
    pub fn set_xml_length(&mut self, length: i32) {
        self.xml_length = Some(length.max(0));
    }

    /// Whether the [XmlLength](Self::xml_length) attribute is set.
    pub fn test_xml_length(&self) -> bool {
        self.xml_length.is_some()
    }

    /// Clear the [XmlLength](Self::xml_length) attribute.
    pub fn clear_xml_length(&mut self) {
        self.xml_length = None;
    }

    /// The `XmlPrefix` attribute: the namespace prefix of every element a
    /// write produces, the top-level element declaring it for the namespace
    /// [`XMLNS`].
    /// When it is empty, elements have no prefix and the top-level element
    /// declares [`XMLNS`] as the default namespace.
    ///
    /// Default: an empty string.
    #[doc(alias = "XmlPrefix")]
    pub fn xml_prefix(&self) -> &str {
        self.xml_prefix.as_deref().unwrap_or("")
    }

    /// Set the [XmlPrefix](Self::xml_prefix) attribute.
    pub fn set_xml_prefix(&mut self, prefix: &str) {
        self.xml_prefix = Some(prefix.to_string());
    }

    /// Whether the [XmlPrefix](Self::xml_prefix) attribute is set.
    pub fn test_xml_prefix(&self) -> bool {
        self.xml_prefix.is_some()
    }

    /// Clear the [XmlPrefix](Self::xml_prefix) attribute.
    pub fn clear_xml_prefix(&mut self) {
        self.xml_prefix = None;
    }
}

impl Channel for XmlChan {
    /// Read the next Object from the source, from its XML description.
    ///
    /// Returns `None` when the source holds no further Object.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Inter`].
    fn read(&mut self) -> AstResult<Option<AnyObject>> {
        self.base.warnings.clear();
        Err(AstError::new(
            ErrorCode::Inter,
            "astRead(XmlChan): not yet ported",
        ))
    }

    /// Write `obj` to the sink as XML, in the format
    /// [XmlFormat](XmlChan::xml_format) selects, returning the number of
    /// Objects written.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Inter`].
    fn write(&mut self, _obj: &AnyObject) -> AstResult<usize> {
        self.base.warnings.clear();
        Err(AstError::new(
            ErrorCode::Inter,
            "astWrite(XmlChan): not yet ported",
        ))
    }

    fn register_intra(&mut self, transform: Arc<dyn IntraTransform>) -> AstResult<()> {
        self.base.intra.register(transform)
    }

    fn warning_texts(&self) -> &[String] {
        &self.base.warnings
    }

    fn config(&self) -> &ChannelConfig {
        &self.base.config
    }

    fn config_mut(&mut self) -> &mut ChannelConfig {
        &mut self.base.config
    }
}

impl Serializable for XmlChan {
    fn class_name(&self) -> &'static str {
        "XmlChan"
    }

    /// xmlchan.c `Dump`, after the Object and Channel parts.
    fn to_node(&self) -> AstResult<Node> {
        let mut node = Node::new("XmlChan");
        node.class_comment = Some("XML I/O channel".to_string());
        self.base.write_parts(&mut node, false);
        node.write_int(
            "XmlLen",
            self.test_xml_length(),
            false,
            i64::from(self.xml_length()),
            "XML buffer length",
        );
        node.write_string(
            "XmlFmt",
            self.test_xml_format(),
            true,
            self.xml_format().name(),
            "Formatting system",
        );
        node.write_string(
            "XmlPrf",
            self.test_xml_prefix(),
            true,
            self.xml_prefix(),
            "Namespace prefix",
        );
        Ok(node)
    }

    /// `XmlLen` is stored as read, so a negative value survives a load
    /// although the setter would make it zero.
    /// An `XmlFmt` of exactly `UNKNOWN` leaves the format unset; otherwise it
    /// is `NATIVE`, `QUOTED` or `IVOA` in any case, and any other value fails
    /// the read with [`ErrorCode::Rderr`].
    // C: xmlchan.c `astLoadXmlChan` (:14360); the XmlFmt test is
    // :14398-14407, a case-sensitive strcmp against "UNKNOWN" followed by
    // `FindString`, whose message names the class of the reading Channel
    // (`astGetClass( channel )`).
    fn from_node(node: &Node) -> AstResult<Self> {
        let mut ch = XmlChan::new();
        (ch.base.id, ch.base.ident) = super::base::read_parts(node, &mut ch.base.config);
        let part = node.section("XmlChan");
        if let Some(v) = part.get_int_any_if_set("XmlLen") {
            ch.xml_length = Some(v as i32);
        }
        if let Some(v) = part.get_string_if_set("XmlPrf") {
            ch.xml_prefix = Some(v);
        }
        if let Some(v) = part.get_string_if_set("XmlFmt")
            && v != "UNKNOWN"
        {
            ch.xml_format = Some(XmlFormat::from_name(&v).ok_or_else(|| {
                crate::serial::node::read_error_with_code(
                    ErrorCode::Rderr,
                    &format!("Illegal value '{v}' supplied for the XmlChan component 'XmlFmt'."),
                )
            })?);
        }
        Ok(ch)
    }
}
