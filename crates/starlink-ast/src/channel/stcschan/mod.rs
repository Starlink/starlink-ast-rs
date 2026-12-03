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
//! A Convex Region cannot be written, since STC-S has no such shape.
//!
//! # See also
//!
//! `astStcsChan`.

// C: stcschan.c. The attribute defaults and the clamp of a negative
// StcsLength to zero are stcschan.c:7790-7981.

use std::io;
use std::path::Path;
use std::sync::Arc;

use super::base::ChannelBase;
use super::source_sink::{FileSink, FileSource};
use super::{Channel, ChannelConfig, Sink, Source};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::IntraTransform;
use crate::serial::AnyObject;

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
}

impl Channel for StcsChan {
    /// Always fails with [`ErrorCode::Inter`]: reading is not available.
    fn read(&mut self) -> AstResult<Option<AnyObject>> {
        Err(AstError::new(
            ErrorCode::Inter,
            "astRead(StcsChan): not yet ported",
        ))
    }

    /// Always fails with [`ErrorCode::Inter`]: writing is not available.
    fn write(&mut self, _obj: &AnyObject) -> AstResult<usize> {
        Err(AstError::new(
            ErrorCode::Inter,
            "astWrite(StcsChan): not yet ported",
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
