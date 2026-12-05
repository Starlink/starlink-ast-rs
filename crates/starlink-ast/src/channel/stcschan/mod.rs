// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! [`StcsChan`] — a Channel that reads and writes STC-S descriptions.
//!
//! STC-S is the compact text form of the IVOA Space-Time Coordinate
//! metadata: a description of an area of sky, time, spectral and velocity
//! coordinates, together with the positions within it and properties such as
//! the resolution and size of the data.
//! A StcsChan converts between that text and AST objects.
//!
//! The attributes [`StcsArea`](StcsChan::stcs_area),
//! [`StcsCoords`](StcsChan::stcs_coords) and
//! [`StcsProps`](StcsChan::stcs_props) select which parts of a description a
//! read returns: the area as a Region, the coordinates as a PointList, the
//! properties as a KeyMap.
//! When more than one is wanted, a read returns a KeyMap holding each of
//! them that the description has.
//! A write takes one Region, PointList or KeyMap of properties and writes it
//! as a description.
//!
//! The properties KeyMap a read returns holds each property as the words of
//! the description, and most numeric properties a second time as numbers,
//! under the property's name with a `D` prefix (`DCENTRE`, `DLOLIMIT`,
//! `DERROR`, ...) and, for the times, `MJDSTART`, `MJDSTOP` and `MJDTIME`.
//! These numeric entries are kept in the KeyMap, as the C library keeps
//! them; a write takes the words and not the numbers.
//!
//! A write puts a space after each value, as the C library does, so a
//! description written on one line (`Indent` zero, the default) ends in a
//! space; laid out over several lines, a line ends in a space unless the
//! value that ends it fills it to `StcsLength`.
//! A program comparing the text line for line has to expect the space.
//!
//! # What is not supported
//!
//! The STC-S space sub-phrase `Convex` is the one shape of the language that
//! is not supported, as AST has no Region for it: reading a description with
//! a Convex fails with [`ErrorCode::Badin`], and writing a properties KeyMap
//! whose space sub-phrase is a Convex fails with [`ErrorCode::Inter`].
//! Other parts of the language that AST cannot represent are replaced with a
//! warning (see [`warnings`](Channel::warnings)): a reference position other
//! than the topocenter in a time or space sub-phrase by the topocenter, a
//! space frame or a spectral reference position AST does not have by one it
//! has, and an error range by its mid value.
//! Others, such as several intervals within one interval sub-phrase or the
//! `LOCAL` time scale, make a read fail with [`ErrorCode::Badin`].
//!
//! # See also
//!
//! `astStcsChan`.

// C: stcschan.c. The attribute defaults and the clamp of a negative
// StcsLength to zero are stcschan.c:7790-7981.
//
// Convex is the one algorithm of the language C leaves unwritten, and so
// the port: ReadSpaceArgs refuses it (stcschan.c:5207-5211, AST__BADIN),
// and MakeSpaceRegion (stcschan.c:2166-2168) and PutRegionProps
// (stcschan.c:2469-2471) report AST__INTER for it. The class description
// lists what is not supported (stcschan.c:85-112).
// The D* entries are made by ReadProps and ReadSpaceArgs and never removed;
// WriteProps writes only the string properties, through AddItem
// (stcschan.c:415). The trailing space is AddItem's, added "if there is
// room" (stcschan.c:534-537).

use std::io;
use std::path::Path;
use std::sync::Arc;

use super::base::ChannelBase;
use super::source_sink::{FileSink, FileSource};
use super::{Channel, ChannelConfig, Sink, Source};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::IntraTransform;
use crate::serial::{AnyObject, Node, Serializable};

mod read;
mod words;
mod write;

/// The default `StcsArea`.
const DEFAULT_STCS_AREA: bool = true;
/// The default `StcsCoords`.
const DEFAULT_STCS_COORDS: bool = false;
/// The default `StcsProps`.
const DEFAULT_STCS_PROPS: bool = false;
/// The default `StcsLength`.
const DEFAULT_STCS_LENGTH: i32 = 70;

/// A [`Channel`] that reads and writes STC-S descriptions.
///
/// See the [module documentation](self) for what a description holds and
/// which attributes choose what a read returns.
///
/// The text is read from a [source](Self::set_source) and written to a
/// [sink](Self::set_sink).
/// [`from_string`](Self::from_string) and
/// [`with_string_sink`](Self::with_string_sink) read from and write to a
/// string, and [`from_file`](Self::from_file) and [`to_file`](Self::to_file)
/// read from and write to a file.
///
/// A description that nests compound regions (`Union`, `Intersection`,
/// `Difference` and `Not`) more than
/// [`MAX_STCS_NESTING`](crate::constants::MAX_STCS_NESTING) deep fails to
/// read with [`ErrorCode::Badin`].
///
/// A StcsChan is saved in the Native encoding with its attributes, as any
/// Object is; but a dump with `StcsCoords` or `StcsProps` set cannot be
/// read back, as the names they are saved under are longer than the Native
/// reader accepts, in the C library as here.
// C: the StcsChan class (stcschan.c).
#[derive(Debug, Clone)]
pub struct StcsChan {
    base: ChannelBase,
    stcs_area: Option<bool>,
    stcs_coords: Option<bool>,
    stcs_props: Option<bool>,
    stcs_length: Option<i32>,
}

impl Default for StcsChan {
    fn default() -> Self {
        Self::new()
    }
}

impl StcsChan {
    /// Create a StcsChan with no source or sink, and every attribute unset.
    ///
    /// Its `Indent` attribute defaults to 0.
    #[doc(alias = "astStcsChan")]
    pub fn new() -> Self {
        let mut base = ChannelBase::default();
        base.config = ChannelConfig::stcschan();
        Self {
            base,
            stcs_area: None,
            stcs_coords: None,
            stcs_props: None,
            stcs_length: None,
        }
    }

    /// Create a `StcsChan` that reads from the given in-memory string, one
    /// line at a time.
    pub fn from_string(text: &str) -> Self {
        let mut chan = Self::new();
        let config = std::mem::take(&mut chan.base.config);
        chan.base = ChannelBase::with_string_source(text);
        chan.base.config = config;
        chan
    }

    /// Create a `StcsChan` with an internal [`StringSink`](super::StringSink)
    /// for writing; see [`into_string`](Self::into_string).
    pub fn with_string_sink() -> Self {
        let mut chan = Self::new();
        let config = std::mem::take(&mut chan.base.config);
        chan.base = ChannelBase::with_string_sink();
        chan.base.config = config;
        chan
    }

    /// Create a `StcsChan` that reads from the file at `path`.
    ///
    /// # Errors
    ///
    /// Passes on the I/O error of opening the file.
    pub fn from_file(path: &Path) -> io::Result<Self> {
        let mut ch = Self::new();
        ch.set_source(Box::new(FileSource::open(path)?));
        Ok(ch)
    }

    /// Create a `StcsChan` that writes to the file at `path`, replacing any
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
    /// StcsChan reads, or `None` when unset.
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

    /// The SinkFile attribute: the name of a text file to which the StcsChan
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

    /// The Ident attribute: a permanent string identifying this StcsChan.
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

    /// The ID attribute: a string identifying this StcsChan, which the library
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

    /// The `StcsArea` attribute: whether a read returns the Region of the
    /// AstroCoordsArea, and a write expects one.
    ///
    /// Default: true.
    #[doc(alias = "StcsArea")]
    pub fn stcs_area(&self) -> bool {
        self.stcs_area.unwrap_or(DEFAULT_STCS_AREA)
    }

    /// Set the [StcsArea](Self::stcs_area) attribute.
    pub fn set_stcs_area(&mut self, value: bool) {
        self.stcs_area = Some(value);
    }

    /// Whether the [StcsArea](Self::stcs_area) attribute is set.
    pub fn test_stcs_area(&self) -> bool {
        self.stcs_area.is_some()
    }

    /// Clear the [StcsArea](Self::stcs_area) attribute.
    pub fn clear_stcs_area(&mut self) {
        self.stcs_area = None;
    }

    /// The `StcsCoords` attribute: whether a read returns the PointList of the
    /// AstroCoords.
    ///
    /// Default: false.
    #[doc(alias = "StcsCoords")]
    pub fn stcs_coords(&self) -> bool {
        self.stcs_coords.unwrap_or(DEFAULT_STCS_COORDS)
    }

    /// Set the [StcsCoords](Self::stcs_coords) attribute.
    pub fn set_stcs_coords(&mut self, value: bool) {
        self.stcs_coords = Some(value);
    }

    /// Whether the [StcsCoords](Self::stcs_coords) attribute is set.
    pub fn test_stcs_coords(&self) -> bool {
        self.stcs_coords.is_some()
    }

    /// Clear the [StcsCoords](Self::stcs_coords) attribute.
    pub fn clear_stcs_coords(&mut self) {
        self.stcs_coords = None;
    }

    /// The `StcsProps` attribute: whether a read returns the properties of the
    /// description as a KeyMap.
    ///
    /// Default: false.
    #[doc(alias = "StcsProps")]
    pub fn stcs_props(&self) -> bool {
        self.stcs_props.unwrap_or(DEFAULT_STCS_PROPS)
    }

    /// Set the [StcsProps](Self::stcs_props) attribute.
    pub fn set_stcs_props(&mut self, value: bool) {
        self.stcs_props = Some(value);
    }

    /// Whether the [StcsProps](Self::stcs_props) attribute is set.
    pub fn test_stcs_props(&self) -> bool {
        self.stcs_props.is_some()
    }

    /// Clear the [StcsProps](Self::stcs_props) attribute.
    pub fn clear_stcs_props(&mut self) {
        self.stcs_props = None;
    }

    /// The `StcsLength` attribute: the most characters in a line of text a write
    /// passes to the sink; a longer description is split over lines.
    ///
    /// Default: 70.
    #[doc(alias = "StcsLength")]
    pub fn stcs_length(&self) -> i32 {
        self.stcs_length.unwrap_or(DEFAULT_STCS_LENGTH)
    }

    /// Set the [StcsLength](Self::stcs_length) attribute.
    /// A negative value is stored as zero.
    pub fn set_stcs_length(&mut self, len: i32) {
        self.stcs_length = Some(len.max(0));
    }

    /// Whether the [StcsLength](Self::stcs_length) attribute is set.
    pub fn test_stcs_length(&self) -> bool {
        self.stcs_length.is_some()
    }

    /// Clear the [StcsLength](Self::stcs_length) attribute.
    pub fn clear_stcs_length(&mut self) {
        self.stcs_length = None;
    }

    /// Keeps the warning `msg` of a condition of importance `level`, if the
    /// ReportLevel is at least `level`.
    ///
    /// With Strict set, the condition is instead the error
    /// [`ErrorCode::Badin`], its message naming `method`.
    // C: channel.c `AddWarning` (channel.c:492).
    fn add_warning(&mut self, level: i32, msg: &str, method: &str) -> AstResult<()> {
        if self.base.config.report_level() >= level {
            if self.base.config.strict() {
                return Err(AstError::new(
                    ErrorCode::Badin,
                    format!("{method}(StcsChan): {msg}"),
                ));
            }
            self.base.warnings.push(msg.to_string());
        }
        Ok(())
    }
}

impl Channel for StcsChan {
    /// Read the next STC-S description from the source.
    ///
    /// The result is what the [StcsArea](StcsChan::stcs_area),
    /// [StcsCoords](StcsChan::stcs_coords) and
    /// [StcsProps](StcsChan::stcs_props) attributes select: the Region of
    /// the AstroCoordsArea, the PointList of the AstroCoords, or the KeyMap
    /// of properties.
    /// When several sub-phrases have them, the Region and the coordinates
    /// are each the Prism of those of the sub-phrases, in the order time,
    /// space, spectral, redshift, simplified.
    /// When one of the three is selected it is returned on its own, or
    /// `None` if the description does not have it, as when the source is
    /// exhausted; the properties are always returned, as an empty KeyMap
    /// when the source is exhausted.
    /// When two or three are selected they are returned in a KeyMap, under
    /// the keys `AREA`, `COORDS` and `PROPS`, each present only if the
    /// description has it.
    ///
    /// The properties KeyMap holds a KeyMap for each sub-phrase, under
    /// `TIME_PROPS`, `SPACE_PROPS`, `VELOCITY_PROPS`, `SPECTRAL_PROPS` and
    /// `REDSHIFT_PROPS`, with each property as written, and the numeric
    /// properties a second time as numbers, under the property name
    /// prefixed with `D` (for the times, `MJDSTART`, `MJDSTOP` and
    /// `MJDTIME`).
    ///
    /// A property AST cannot represent exactly, such as a velocity
    /// sub-phrase or a reference position other than the topocenter for a
    /// time or sky frame, is replaced or ignored with a warning; see
    /// [`warnings`](Channel::warnings).
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Badin`] for a description that is not valid STC-S, or
    ///   that AST cannot represent, such as one with an unknown time scale
    ///   or units AST does not support, and with Strict set for the first
    ///   condition that would be a warning.
    /// - [`ErrorCode::Bgwrd`] for a word that is too long.
    /// - [`ErrorCode::Attin`] when none of StcsArea, StcsCoords and
    ///   StcsProps is set, reported after the description is read.
    // C: stcschan.c `Read`; channel.c `astRead_` clears the warnings first.
    fn read(&mut self) -> AstResult<Option<AnyObject>> {
        self.base.warnings.clear();
        read::read(self)
    }

    /// Write `obj` to the sink as an STC-S description.
    ///
    /// `obj` is a Region, or a KeyMap holding a Region under `AREA`, a
    /// Region of positions under `COORDS` and a KeyMap of properties under
    /// `PROPS`, as a read with all of StcsArea, StcsCoords and StcsProps
    /// set returns, or a KeyMap of properties as a read returns them.
    /// The properties fill in what the Regions do not give, such as the
    /// resolution, and set how the values are formatted.
    /// When [`Indent`](ChannelConfig::indent) is not zero the description is
    /// laid out over lines of at most [StcsLength](StcsChan::stcs_length)
    /// characters, each sub-phrase starting a new line; otherwise it is one
    /// line.
    ///
    /// Returns 1, or 0 for a Region STC-S cannot describe, such as a
    /// NullRegion that is not negated, a Convex or a Region whose shape
    /// changes in the Frame it represents; a warning says why (see
    /// [`warnings`](Channel::warnings)).
    /// An object that is neither a Region nor a KeyMap, or a KeyMap with
    /// nothing to write, adds a warning, writes nothing and returns 1.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Badin`] with Strict set, for the first condition that
    ///   would be a warning.
    /// - Those of finding the properties of the Regions and of writing to
    ///   the sink.
    // C: stcschan.c `Write`; channel.c `astWrite_` clears the warnings first.
    fn write(&mut self, obj: &AnyObject) -> AstResult<usize> {
        self.base.warnings.clear();
        write::write(self, obj)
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

impl Serializable for StcsChan {
    fn class_name(&self) -> &'static str {
        "StcsChan"
    }

    /// stcschan.c `Dump`, after the Object and Channel parts.
    fn to_node(&self) -> AstResult<Node> {
        let mut node = Node::new("StcsChan");
        node.class_comment = Some("STC-S I/O Channel".to_string());
        self.base.write_parts(&mut node, false);
        let area = self.stcs_area();
        node.write_int(
            "StcsArea",
            self.test_stcs_area(),
            false,
            i64::from(area),
            if area {
                "Read the STC CoordinatesArea component"
            } else {
                "Do not read the STC CoordinatesArea component"
            },
        );
        let coords = self.stcs_coords();
        node.write_int(
            "StcsCoords",
            self.test_stcs_coords(),
            false,
            i64::from(coords),
            if coords {
                "Read the STC Coordinates component"
            } else {
                "Do not read the STC Coordinates component"
            },
        );
        let props = self.stcs_props();
        node.write_int(
            "StcsProps",
            self.test_stcs_props(),
            false,
            i64::from(props),
            if props {
                "Read the STC-S properties"
            } else {
                "Do not read the STC-S properties"
            },
        );
        node.write_int(
            "StcsLen",
            self.test_stcs_length(),
            false,
            i64::from(self.stcs_length()),
            "STC-S buffer length",
        );
        Ok(node)
    }

    /// stcschan.c `astLoadStcsChan`: the three flags go through their
    /// setters, but `StcsLen` is stored as read, so a negative value
    /// survives a load although the setter would make it zero.
    fn from_node(node: &Node) -> AstResult<Self> {
        let mut ch = StcsChan::new();
        (ch.base.id, ch.base.ident) = super::base::read_parts(node, &mut ch.base.config);
        let part = node.section("StcsChan");
        if let Some(v) = part.get_int_any_if_set("StcsArea") {
            ch.set_stcs_area(v != 0);
        }
        if let Some(v) = part.get_int_any_if_set("StcsCoords") {
            ch.set_stcs_coords(v != 0);
        }
        if let Some(v) = part.get_int_any_if_set("StcsProps") {
            ch.set_stcs_props(v != 0);
        }
        if let Some(v) = part.get_int_any_if_set("StcsLen") {
            ch.stcs_length = Some(v as i32);
        }
        Ok(ch)
    }
}
