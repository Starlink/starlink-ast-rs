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
//!   Objects are read from documents in it (see "Reading STC-X documents"
//!   below) but are not written in it: a write with this format writes the
//!   NATIVE form.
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
//! sink, a longer line being split, where it can, after an attribute value
//! or before a space, and a value too long for a line where the length runs
//! out; a read joins the lines again.
//! [XmlPrefix](XmlChan::xml_prefix) gives every element written a namespace
//! prefix.
//!
//! An XmlChan's defaults differ from other Channels':
//! [`Comment`](ChannelConfig::comment) is false, [`Full`](ChannelConfig::full)
//! is [`Minimal`](crate::Full::Minimal) and Indent is 0; XmlLength is 0, meaning no limit, and XmlPrefix is
//! empty.
//! With Comment set, the description of each class is written as an XML
//! comment, the first thing in its element, and the comment on each value
//! or nested Object as a `desc` attribute.
//!
//! # Examples
//!
//! A FrameSet joining a two-dimensional Frame to a SkyFrame by a UnitMap,
//! written with the defaults, is one line:
//!
//! ```
//! use starlink_ast::frames::{BasicFrameBuilder, FrameRef, FrameSet, SkyFrame};
//! use starlink_ast::mappings::UnitMap;
//! use starlink_ast::{AnyObject, Channel, XmlChan};
//!
//! let frame = BasicFrameBuilder::new(2).title("A new title").build()?;
//! let mut frameset = FrameSet::new(Box::new(frame));
//! frameset.add_frame(
//!     FrameRef::Base,
//!     Box::new(UnitMap::new(2)?),
//!     Box::new(SkyFrame::unset_system()),
//! )?;
//! let mut chan = XmlChan::with_string_sink();
//! chan.write(&AnyObject::FrameSet(frameset))?;
//! # let one_line = r#"<FrameSet xmlns="http://www.starlink.ac.uk/ast/xml/"><_attribute name="Nframe" value="2"/><_attribute name="Currnt" value="2"/><_attribute name="Lnk2" value="1"/><Frame label="Frm1"><_attribute name="Title" value="A new title"/><_attribute name="Naxes" value="2"/><Axis label="Ax1"/><Axis label="Ax2"/></Frame><SkyFrame label="Frm2"><_attribute name="Naxes" value="2"/><SkyAxis label="Ax1"/><SkyAxis label="Ax2"/><_isa class="Frame"/></SkyFrame><UnitMap label="Map2"><_attribute name="Nin" value="2"/><_isa class="Mapping"/></UnitMap></FrameSet>
//! # "#;
//! assert_eq!(chan.into_string(), one_line);
//! # Ok::<(), starlink_ast::error::AstError>(())
//! ```
//!
//! ```xml
//! <FrameSet xmlns="http://www.starlink.ac.uk/ast/xml/"><_attribute name="Nframe" value="2"/><_attribute name="Currnt" value="2"/><_attribute name="Lnk2" value="1"/><Frame label="Frm1"><_attribute name="Title" value="A new title"/><_attribute name="Naxes" value="2"/><Axis label="Ax1"/><Axis label="Ax2"/></Frame><SkyFrame label="Frm2"><_attribute name="Naxes" value="2"/><SkyAxis label="Ax1"/><SkyAxis label="Ax2"/><_isa class="Frame"/></SkyFrame><UnitMap label="Map2"><_attribute name="Nin" value="2"/><_isa class="Mapping"/></UnitMap></FrameSet>
//! ```
//!
//! With Indent 1, Comment set and XmlFormat QUOTED, it is:
//!
//! ```xml
//! <FrameSet xmlns="http://www.starlink.ac.uk/ast/xml/">
//!    <!--Set of inter-related coordinate systems-->
//!    <_attribute name="Nframe" value="2" desc="Number of Frames in FrameSet"/>
//!    <_attribute name="Currnt" value="2" desc="Index of current Frame"/>
//!    <_attribute name="Lnk2" value="1" desc="Node 2 is derived from node 1"/>
//!    <Frame label="Frm1" desc="Frame number 1">
//!       <!--Coordinate system description-->
//!       <_attribute name="Title" quoted="true" value="A new title" desc="Title of coordinate system"/>
//!       <_attribute name="Naxes" value="2" desc="Number of coordinate axes"/>
//!       <Axis label="Ax1" desc="Axis number 1">
//!          <!--Coordinate axis-->
//!       </Axis>
//!       <Axis label="Ax2" desc="Axis number 2">
//!          <!--Coordinate axis-->
//!       </Axis>
//!    </Frame>
//!    <SkyFrame label="Frm2" desc="Frame number 2">
//!       <!--Description of celestial coordinate system-->
//!       <_attribute name="Naxes" value="2" desc="Number of coordinate axes"/>
//!       <SkyAxis label="Ax1" desc="Axis number 1">
//!          <!--Celestial coordinate axis-->
//!       </SkyAxis>
//!       <SkyAxis label="Ax2" desc="Axis number 2">
//!          <!--Celestial coordinate axis-->
//!       </SkyAxis>
//!       <_isa class="Frame" desc="Coordinate system description"/>
//!    </SkyFrame>
//!    <UnitMap label="Map2" desc="Mapping between nodes 1 and 2">
//!       <!--Unit (null) Mapping-->
//!       <_attribute name="Nin" value="2" desc="Number of input coordinates"/>
//!       <_isa class="Mapping" desc="Mapping between coordinate systems"/>
//!    </UnitMap>
//! </FrameSet>
//! ```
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
//! # Reading STC-X documents
//!
//! An element in an IVOA namespace, one whose URI holds `STC`, `stc`, `IVOA`
//! or `ivoa`, is read as a description in the V1.20 draft of STC-X.
//! An Object is made from an `STCResourceProfile`, `SearchLocation`,
//! `CatalogEntryLocation` or `ObservationLocation` element, which give an
//! [`StcResourceProfile`](crate::regions::StcResourceProfile),
//! [`StcSearchLocation`](crate::regions::StcSearchLocation),
//! [`StcCatalogEntryLocation`](crate::regions::StcCatalogEntryLocation) and
//! [`StcObsDataLocation`](crate::regions::StcObsDataLocation) respectively,
//! from an `ObsDataLocation` element, which gives an `StcObsDataLocation`
//! holding the observatory position, and from an `AstroCoordSystem`,
//! `TimeFrame`, `SpaceFrame`, `SpectralFrame` or `RedshiftFrame` element,
//! which gives the Frame it describes.
//! Any other IVOA element is one from which no Object can be made, passed
//! over with Skip set.
//!
//! STC-X describes much that AST cannot represent.
//! What a reader ignores, or replaces with a default, is reported as a
//! warning at [`ReportLevel::Changes`](crate::ReportLevel::Changes),
//! available from [`Channel::warnings`] after the read; with
//! [`Strict`](ChannelConfig::strict) set, each such condition is instead the
//! error [`ErrorCode::Badin`].
//! What a reader cannot read at all is an error whatever Strict says.
//!
//! # What is not supported
//!
//! STC-X 1.30, the namespace of the adopted standard.
//! An element in the namespace of STC-X 1.30 (a URI holding `stc-v1.30`)
//! whose name would make an Object in V1.20 is refused when the format is
//! IVOA, whether set or taken from the document, with [`ErrorCode::Badin`]
//! and the message
//! `astRead(XmlChan): The document's namespace "<uri>" is STC-X 1.30;
//! XmlChan reads only the V1.20 draft of STC-X.`, with Skip set or clear.
//! With XmlFormat set to NATIVE or QUOTED, such an element is read as a
//! description in that format instead, which fails as no class has its
//! name.
//!
//! No Object is written in the IVOA format.
//!
//! # Differences from the C library
//!
//! - A value that is the bad value, written `&lt;bad&gt;`, reads back as
//!   [`BAD_VALUE`](crate::constants::BAD_VALUE), where the C library reads
//!   the value and then reports its element as not recognised.
//! - An `_attribute` element without a `value` is an error wherever it is,
//!   where the C library reports it only when a loader asks for it: it
//!   reports one that no loader asks for as an element not recognised, and
//!   says nothing of one marked as a default.
//! - A write with an XmlLength shorter than an attribute and its value
//!   ends, where the C library writes empty lines without end.
//! - A line is never split inside a character of several bytes: a cut that
//!   would fall inside one falls after it, where the C library counts and
//!   cuts bytes.
//! - A numeric character reference such as `&#65;` is decoded to the
//!   character it names, and any entity reference other than the five
//!   predefined ones is not well-formed XML, [`ErrorCode::Xmlwf`], where the
//!   C library keeps both as they are written.
//!   A carriage return before a line feed within a source line is kept,
//!   where the C library drops it from character data.
//! - When a description holds things no loader used in more than one place,
//!   the first reported is the first in the text, nested Objects first,
//!   where the C library reports the first in the order its loaders read.
//! - A value marked `quoted`, unless it is itself marked as a default,
//!   makes the format of the document read QUOTED, where the C library
//!   notes the mark only on a string value a loader reads: a value read as a
//!   number, a value no loader reads and a value inside an Object marked as
//!   a default do not count there.
//! - An element nested more than
//!   [`MAX_XML_NESTING`](crate::constants::MAX_XML_NESTING) deep, counting
//!   the elements around it, fails the read with [`ErrorCode::Lderr`], where
//!   the C library reads on until its stack overflows.
//!   Objects nested as deep as a Native dump may hold them still read.
//! - An element in the namespace of STC-X 1.30 is refused, as described in
//!   "What is not supported", where the C library reads it with its V1.20
//!   readers and makes from it what it can.
//! - The text of a processing instruction quoted in an error message is
//!   written `<?target data?>`, where the C library writes the target and
//!   then the data after a space.
//! - The tag quoted in an error message about an element keeps its
//!   `definedby` attribute, which the C library leaves out.
//! - The text of an STC-X `<Equinox>` element is applied as it is read,
//!   where the C library cuts it at its first newline and strips quotes
//!   around it; the two differ only for text over several lines.
//! - A value an STC-X reader cuts to a length, such as a tag or an item
//!   quoted in a message, is never cut inside a character of several bytes:
//!   the cut falls before it, where the C library cuts bytes.
//! - An STC-X observatory longitude or latitude whose text cannot be read
//!   as an angle fails the read with [`ErrorCode::Attin`], where the C
//!   library reports a bad attribute name.
//! - Defects of the C library's STC-X readers that crash, dereference a
//!   missing element or read a value never set are not mirrored: the port
//!   fails the read with an error, or leaves the value unset or empty.
//!   Nor are two that change the values read: the reference position of an
//!   `AstroCoordArea` is formatted with each value on its own axis, and a
//!   Circle's center and radius are converted out of place, where the C
//!   library's conversion overwrites its own input.
//! - Oddities of the C library's STC-X readers are kept, including some
//!   that change the Object read: a per-axis unit list such as `deg deg` is
//!   given whole to the unit mapper when a Circle's center and radius are
//!   converted; the unit of a two- or three-dimensional interval is given
//!   to its first axis only; and the test for an angular redshift unit is
//!   made with its operands reversed, so that only an empty `unit` fails
//!   the read and an angular unit such as `deg` is read without a report.
//!   The wording of some warnings, typos included, is kept too.
//! - `docs/issues/c-library-quirks.md` in the source repository lists each
//!   STC-X reader defect and oddity, and says which the port mirrors.
//!
//! # See also
//!
//! `astXmlChan`.

// C: xmlchan.c. The attribute defaults and the clamp of a negative
// XmlLength to zero are xmlchan.c:13243-13475; Dump is :13585 and the
// loader :14401.
//
// The first difference from C: xmlchan.c `ReadDouble` (:7321-7336) gives
// AST__BAD for "<bad>" without the `Remove` (:7337) that takes the element
// out of its container once its value is read, so the container's own
// `Remove` (:8966-8986) reports it. The second: the "No value" errors of
// the `Read<Type>` functions (:7342, :7451, :7561, :7769) are raised only
// for the element `FindAttribute` (:4045) finds, which is never a default.
// The third is xmlchan.c `OutputText` (:6031-6195); see
// `write::output_text`.
//
// The IVOA (STC-X) readers, the element-to-Object readers of
// xmlchan.c:498-2168 and :2511-4038, are in `ivoa`. The C defects they do
// not mirror, and the oddities they do (CircleReader's whole `unit="deg deg"`
// list given to the unit mapper, RedshiftSys's reversed `strstr`, the
// "Assuminga" warning), are in docs/issues/c-library-quirks.md. The
// differences listed above: the processing-instruction text is xmlchan.c
// :9002, `GetTag`'s `definedby` stripping :5095-5108, the Equinox text
// object.c `astSet` :5022-5055, and the ObsLon/ObsLat routing ends in
// AST__BADAT where the port gives AST__ATTIN (`reg_set_obs` in ivoa/stc.rs).

use std::io;
use std::path::Path;
use std::sync::Arc;

use super::base::ChannelBase;
use super::source_sink::{FileSink, FileSource};
use super::{Channel, ChannelConfig, Sink, Source};
use crate::error::{AstResult, ErrorCode};
use crate::mappings::IntraTransform;
use crate::mappings::intramap::with_registry;
use crate::serial::node::with_read_channel;
use crate::serial::{
    AnyObject, Node, Serializable, any_object_from_node, any_object_to_node, has_loader,
};

mod ivoa;
mod read;
mod tree;
mod write;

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
    // C: xmlchan.c `FindString` (:4565), which compares with `Ustrcmp`,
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
    /// Its `Comment` attribute defaults to false, `Full` to
    /// [`Full::Minimal`](crate::Full::Minimal) and `Indent` to 0.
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

impl XmlChan {
    /// The body of [`Channel::read`], which leaves the format default as
    /// the document sets it, whether or not the read succeeds.
    // C: xmlchan.c `Read` (:7048-7135), its parts in order: the format
    // default reset (:7096-7097), `ReadXmlText` (:7105), `MakeAstFromXml`
    // (:7117) and `Remove` (:7121), and the annulling of the document after
    // an error (:7125).
    fn read_object(&mut self) -> AstResult<Option<AnyObject>> {
        self.format_default = XmlFormat::Native;
        let skip = self.base.config.skip();
        let Self {
            base,
            context,
            format_default,
            ..
        } = self;
        // C: xmlchan.c `IsUsable` (:5217-5314). An element in an IVOA
        // namespace makes the format default IVOA, whether or not it is
        // usable.
        let mut usable = |elem: &tree::XmlElement| {
            let mut result = false;
            let class = ivoa::find_ivoa_class(elem);
            if class.is_ivoa {
                if class.reader.is_some() {
                    result = true;
                }
                *format_default = XmlFormat::Ivoa;
            }
            let uri = elem.namespace.as_deref();
            if !result && uri.is_none_or(|uri| uri == XMLNS) {
                result = has_loader(&elem.name);
            }
            result
        };
        let Some(elem) = tree::read_usable_element(base, context, skip, &mut usable)? else {
            return Ok(None);
        };
        let result = self.make_object(&elem);
        if result.is_err() {
            self.context.discard_document();
        }
        result.map(Some)
    }

    /// The Object made from `elem`, once it is checked that the loaders
    /// used everything in it.
    // C: xmlchan.c `MakeAstFromXml` (:5319-5442) and `Remove` (:8900).
    fn make_object(&mut self, elem: &tree::XmlElement) -> AstResult<AnyObject> {
        // C: xmlchan.c:5380-5396. C reads an element of any IVOA namespace
        // with its V1.20 readers; refusing STC-X 1.30 is the port's own.
        // The readers use the element without taking items out of it, so
        // there is no leftover report, which C prevents by deleting every
        // item after the reader returns.
        if self.xml_format() == XmlFormat::Ivoa {
            let class = ivoa::find_ivoa_class(elem);
            if class.version == Some(ivoa::StcxVersion::V1_30) {
                return Err(ivoa::v1_30_refusal(
                    elem.namespace.as_deref().unwrap_or_default(),
                ));
            }
            if class.is_ivoa
                && let Some(reader) = class.reader
            {
                return reader(self, elem);
            }
            return Err(ivoa::no_reader(elem));
        }
        let mut saw_quoted = false;
        let node = read::node_from_element(elem, &mut saw_quoted)?;
        // C: xmlchan.c:7758-7762.
        if saw_quoted && self.format_default == XmlFormat::Native {
            self.format_default = XmlFormat::Quoted;
        }
        let object = with_registry(&self.base.intra, || {
            with_read_channel("XmlChan", || any_object_from_node(&node))
        })?;
        read::report_leftovers(elem, &node)?;
        Ok(object)
    }
}

impl Channel for XmlChan {
    /// Read the next Object from the source, from its XML description.
    ///
    /// Returns `None` when the source holds no further Object.
    /// See the [module documentation](self) for how a read finds its
    /// Object and how it sets the default of
    /// [XmlFormat](XmlChan::xml_format).
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Badin`] for an element from which no Object can be
    ///   made, with Skip clear; an `_attribute` element without a `value`,
    ///   or an `_isa` element without a `class`; a value that is not of the
    ///   type its loader expects; and anything in an Object's element that
    ///   the Object does not use.
    /// - [`ErrorCode::Xmlwf`] for text that is not well-formed XML, and
    ///   [`ErrorCode::Xmlcm`] for character data outside every element.
    /// - [`ErrorCode::Badin`] for an element in the namespace of STC-X 1.30
    ///   when the format is IVOA, and for an STC-X document a reader refuses:
    ///   one that does not hold what the reader needs, or, with Strict set,
    ///   one that holds what AST cannot represent.
    /// - [`ErrorCode::Inter`] when the format is IVOA and the element is not
    ///   an IVOA element from which an Object can be made, as for a NATIVE
    ///   document read with XmlFormat set to IVOA.
    /// - The error of the loader of the Object's class, or of making the
    ///   Object an STC-X document describes.
    // C: xmlchan.c `Read` (:7048-7135).
    fn read(&mut self) -> AstResult<Option<AnyObject>> {
        self.base.take_read_error()?;
        self.base.warnings.clear();
        let before = self.format_default;
        let result = self.read_object();
        if result.is_err() {
            self.format_default = before;
        }
        self.base.take_read_error()?;
        result
    }

    /// Write `obj` to the sink as XML, in the format
    /// [XmlFormat](XmlChan::xml_format) selects and the layout of the
    /// [module documentation](self), returning the number of Objects
    /// written, which is 1.
    ///
    /// # Errors
    ///
    /// The error of the sink, or of describing the Object.
    // C: xmlchan.c `WriteEnd` (:12427-12558), which shows the whole element
    // tree once the top-level Object's description is complete and passes
    // each of its lines through `OutputText`.
    fn write(&mut self, obj: &AnyObject) -> AstResult<usize> {
        self.base.warnings.clear();
        let node = any_object_to_node(obj)?;
        let config = &self.base.config;
        let options = write::XmlRenderOptions {
            indent: config.indent() != 0,
            comment: config.comment(),
            full: config.full() as i32,
            quoted: self.xml_format() == XmlFormat::Quoted,
            prefix: self.xml_prefix(),
        };
        let text = write::render(&node, &options)?;
        let mxlen = self.xml_length();
        let base = &self.base;
        let mut put = |line: &str| base.write_line("XmlChan", line);
        // C: xmlchan.c:12515-12525; text after the last newline is written
        // only when there is some.
        let mut rest = text.as_str();
        while let Some(d) = rest.find('\n') {
            write::output_text(&rest[..d], mxlen, &mut put)?;
            rest = &rest[d + 1..];
        }
        if !rest.is_empty() {
            write::output_text(rest, mxlen, &mut put)?;
        }
        Ok(1)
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
        self.base.write_parts(&mut node, false)?;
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
    // C: xmlchan.c `astLoadXmlChan` (:14401); the XmlFmt test is
    // :14439-14448, a case-sensitive strcmp against "UNKNOWN" followed by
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

impl crate::keymap::assoc::HasAssocKeyMap for XmlChan {
    fn assoc_keymap_mut(&mut self) -> &mut crate::keymap::assoc::AssocKeyMap {
        &mut self.base.assoc
    }
}
