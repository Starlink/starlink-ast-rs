// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Channel I/O abstraction for reading and writing AST objects.
//!
//! A [`Channel`] connects a [`Source`] (text line supplier) and a [`Sink`]
//! (text line consumer) to the serialization machinery, allowing AST objects
//! to be read from and written to external storage.
//!
//! The built-in [`NativeChannel`] uses the AST Native text format, and
//! [`MocChan`] the IVOA MOC serializations.
//! A [`YamlChan`] reads the WCS of an ASDF file.

pub(crate) mod base;
pub mod mocchan;
pub mod native;
pub mod source_sink;
pub mod stcschan;
pub mod xmlchan;
pub mod yamlchan;

use std::sync::Arc;

use crate::error::AstResult;
use crate::keymap::KeyMap;
use crate::mappings::IntraTransform;
use crate::serial::AnyObject;

pub use mocchan::{MocChan, MocFormat};
pub use native::NativeChannel;
pub use source_sink::{FileSink, FileSource, StringSink, StringSource};
pub use stcschan::StcsChan;
pub use xmlchan::{XmlChan, XmlFormat};
pub use yamlchan::{YamlChan, YamlEncoding};

/// How much detail a Channel includes in the text it writes: the values of
/// its [Full](ChannelConfig::full) attribute.
///
/// Values that are set are always written, whichever it is.
/// Each has the integer that stands for it in an attribute string, such as
/// `Full=-1`, and in a dump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Full {
    /// No default values.
    Minimal = -1,
    /// The default values that are useful to a reader, as comments; in a
    /// [`NativeChannel`]'s text these are lines that begin with `#`.
    Standard = 0,
    /// Every default value, as a comment, and the class marker of each class
    /// that wrote no items.
    Maximum = 1,
}

impl From<i32> for Full {
    /// Any positive integer is [`Maximum`](Self::Maximum), and any negative
    /// one [`Minimal`](Self::Minimal).
    // C: channel.c `SetFull`.
    fn from(value: i32) -> Self {
        match value {
            ..0 => Full::Minimal,
            0 => Full::Standard,
            1.. => Full::Maximum,
        }
    }
}

/// Which conditions met while reading or writing an object a Channel
/// reports: the values of its [ReportLevel](ChannelConfig::report_level)
/// attribute, each of which includes those before it.
///
/// Each has the integer that stands for it in an attribute string, such as
/// `ReportLevel=3`, and in a dump.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum ReportLevel {
    /// No conditions.
    None = 0,
    /// The conditions that change significant information, such as an item in
    /// an object's description that a [`NativeChannel`] does not recognize,
    /// which may have been added by a later version of AST (the default).
    #[default]
    Changes = 1,
    /// Those, and significant default values, such as the time scale assumed
    /// when an object read names none.
    Defaults = 2,
    /// Those, and any other conditions of interest that have no significant
    /// effect, such as the use of a synonym.
    All = 3,
}

impl From<i32> for ReportLevel {
    /// Any integer above 3 is [`All`](Self::All), and any negative one
    /// [`None`](Self::None).
    // C: channel.c `AddWarning`, which reports a condition if the integer is
    // at least the condition's level, 1, 2 or 3.
    fn from(value: i32) -> Self {
        match value {
            ..=0 => ReportLevel::None,
            1 => ReportLevel::Changes,
            2 => ReportLevel::Defaults,
            3.. => ReportLevel::All,
        }
    }
}

/// The attributes every Channel has, which control how objects are read
/// and written.
///
/// Each attribute is either set or unset, and an unset one takes the
/// default its getter states.
/// [`Channel::config`] and [`Channel::config_mut`] give a Channel's
/// attributes:
///
/// - [Comment](Self::comment): whether written text includes comments.
/// - [Full](Self::full): how much detail written text includes.
/// - [Indent](Self::indent): the indentation of nested objects in written
///   text.
/// - [ReportLevel](Self::report_level): which conditions met while reading
///   are reported.
/// - [Skip](Self::skip): whether data between objects are passed over when
///   reading.
/// - [Strict](Self::strict): whether a reported condition is an error
///   rather than a warning.
// C: the Channel class's attributes (channel.c). A Channel's dump records
// only those that are set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelConfig {
    comment: Option<bool>,
    full: Option<Full>,
    skip: Option<bool>,
    strict: Option<bool>,
    indent: Option<i32>,
    report_level: Option<i32>,
    /// The class's default `Skip`: true for a FitsChan (fitschan.c
    /// `GetSkip`), false otherwise.
    default_skip: bool,
    /// The class's default `Full`: `Minimal` for a FitsChan (fitschan.c
    /// `GetFull`) and an XmlChan (xmlchan.c `GetFull`), `Standard` otherwise.
    default_full: Full,
    /// The class's default `Indent`: 0 for an StcsChan (stcschan.c
    /// `GetIndent`), 3 otherwise.
    default_indent: i32,
    /// The class's default `Comment`: false for an XmlChan (xmlchan.c
    /// `GetComment`), true otherwise.
    default_comment: bool,
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self {
            comment: None,
            full: None,
            skip: None,
            strict: None,
            indent: None,
            report_level: None,
            default_skip: false,
            default_full: Full::Standard,
            default_indent: 3,
            default_comment: true,
        }
    }
}

impl ChannelConfig {
    /// The attributes of an StcsChan, whose `Indent` defaults to 0.
    pub(crate) fn stcschan() -> Self {
        Self {
            default_indent: 0,
            ..Self::default()
        }
    }

    /// The attributes of an XmlChan, whose `Comment` defaults to false,
    /// `Full` to -1 and `Indent` to 0.
    pub(crate) fn xmlchan() -> Self {
        Self {
            default_comment: false,
            default_full: Full::Minimal,
            default_indent: 0,
            ..Self::default()
        }
    }

    /// The attributes of a YamlChan, whose `Indent` defaults to 2.
    pub(crate) fn yamlchan() -> Self {
        Self {
            default_indent: 2,
            ..Self::default()
        }
    }

    /// The attributes of a FitsChan, whose `Skip` defaults to true and
    /// `Full` to -1.
    pub(crate) fn fitschan() -> Self {
        Self {
            default_skip: true,
            default_full: Full::Minimal,
            ..Self::default()
        }
    }

    /// The `Comment` attribute: whether text written includes comments that
    /// describe each item.
    ///
    /// Default: true, except for an XmlChan, where it is false.
    ///
    /// A [`NativeChannel`] ends each line it writes with a comment saying
    /// what the item is.
    /// A [`FitsChan`] writing in the `NATIVE` encoding surrounds the object
    /// with banners of `COMMENT` cards and gives each card a comment.
    /// A [`MocChan`] ignores it.
    ///
    /// [`FitsChan`]: crate::fitschan::FitsChan
    #[doc(alias = "Comment")]
    pub fn comment(&self) -> bool {
        self.comment.unwrap_or(self.default_comment)
    }

    /// Set the [Comment](Self::comment) attribute.
    pub fn set_comment(&mut self, comment: bool) {
        self.comment = Some(comment);
    }

    /// Whether the [Comment](Self::comment) attribute is set.
    pub fn test_comment(&self) -> bool {
        self.comment.is_some()
    }

    /// Clear the [Comment](Self::comment) attribute.
    pub fn clear_comment(&mut self) {
        self.comment = None;
    }

    /// The `Full` attribute: how much detail text written includes.
    ///
    /// Default: [`Full::Standard`], or [`Full::Minimal`] for a [`FitsChan`].
    ///
    /// [`Full`] describes the values.
    /// A [`NativeChannel`] and a [`FitsChan`] writing in the `NATIVE`
    /// encoding use it; a [`MocChan`] ignores it.
    ///
    /// [`FitsChan`]: crate::fitschan::FitsChan
    #[doc(alias = "Full")]
    pub fn full(&self) -> Full {
        self.full.unwrap_or(self.default_full)
    }

    /// Set the [Full](Self::full) attribute.
    pub fn set_full(&mut self, full: Full) {
        self.full = Some(full);
    }

    /// Whether the [Full](Self::full) attribute is set.
    pub fn test_full(&self) -> bool {
        self.full.is_some()
    }

    /// Clear the [Full](Self::full) attribute.
    pub fn clear_full(&mut self) {
        self.full = None;
    }

    /// The `Skip` attribute: whether a read passes over data between
    /// objects.
    ///
    /// Default: false, or true for a [`FitsChan`].
    ///
    /// When it is false, a [`NativeChannel`]'s source must hold nothing
    /// but object descriptions, comments and blank lines, and a read that
    /// meets anything else fails with [`ErrorCode::Badin`].
    /// When it is true, anything before the next object's `Begin` line is
    /// passed over.
    ///
    /// A FitsChan reading in the `NATIVE` encoding passes over the cards
    /// before the object's description when it is true; when it is false,
    /// any of those cards other than a commentary card is an error.
    /// A [`MocChan`] ignores it.
    ///
    /// [`FitsChan`]: crate::fitschan::FitsChan
    /// [`ErrorCode::Badin`]: crate::error::ErrorCode::Badin
    #[doc(alias = "Skip")]
    pub fn skip(&self) -> bool {
        self.skip.unwrap_or(self.default_skip)
    }

    /// Set the [Skip](Self::skip) attribute.
    pub fn set_skip(&mut self, skip: bool) {
        self.skip = Some(skip);
    }

    /// Whether the [Skip](Self::skip) attribute is set.
    pub fn test_skip(&self) -> bool {
        self.skip.is_some()
    }

    /// Clear the [Skip](Self::skip) attribute.
    pub fn clear_skip(&mut self) {
        self.skip = None;
    }

    /// The `Strict` attribute: whether a condition a read reports is an
    /// error rather than a warning.
    ///
    /// Default: false.
    ///
    /// When it is false, a read goes on after a condition the
    /// [ReportLevel](Self::report_level) selects, and the condition is
    /// added to the warnings that [`Channel::warnings`] returns.
    /// When it is true, such a condition makes a [`NativeChannel`]'s read
    /// fail with [`ErrorCode::Badin`].
    /// A NativeChannel reports an item it does not recognize in an object's
    /// description, such as an attribute added by a later version of AST or
    /// a misspelled one in a hand-edited description: by default the item
    /// is ignored, which leaves that attribute at its default value, and
    /// with Strict set the error names it.
    ///
    /// In a [`FitsChan`], a condition its Warnings attribute names, met by
    /// any method that reads or stores cards, is with Strict set the error
    /// [`ErrorCode::Badin`] at the point it is met: the method stops there,
    /// and no `ASTWARN` cards or warnings are stored for it.
    /// A FitsChan with Clean set, or a ReportLevel below 1, reports no
    /// conditions this way.
    /// A [`StcsChan`] read with Strict set fails with [`ErrorCode::Badin`]
    /// at the first condition its ReportLevel selects.
    /// A [`MocChan`] reports no conditions.
    ///
    /// [`FitsChan`]: crate::fitschan::FitsChan
    /// [`ErrorCode::Badin`]: crate::error::ErrorCode::Badin
    #[doc(alias = "Strict")]
    pub fn strict(&self) -> bool {
        self.strict.unwrap_or(false)
    }

    /// Set the [Strict](Self::strict) attribute.
    pub fn set_strict(&mut self, strict: bool) {
        self.strict = Some(strict);
    }

    /// Whether the [Strict](Self::strict) attribute is set.
    pub fn test_strict(&self) -> bool {
        self.strict.is_some()
    }

    /// Clear the [Strict](Self::strict) attribute.
    pub fn clear_strict(&mut self) {
        self.strict = None;
    }

    /// The `Indent` attribute: the number of spaces by which written text
    /// indents each level of nested objects.
    ///
    /// Default: 3 for every channel class except an StcsChan, where it is 0.
    ///
    /// With Indent 0, or a negative Indent, nested objects are not
    /// indented, though every line still starts with one character, a
    /// space or the `#` of a default value.
    /// A [`NativeChannel`] uses it; a [`FitsChan`] and a [`MocChan`] ignore
    /// it.
    ///
    /// [`FitsChan`]: crate::fitschan::FitsChan
    #[doc(alias = "Indent")]
    pub fn indent(&self) -> i32 {
        self.indent.unwrap_or(self.default_indent)
    }

    /// Set the [Indent](Self::indent) attribute.
    /// Any value is stored, a negative one included.
    /// [`YamlChan::set_indent`] is the setter that refuses a value a
    /// YamlChan cannot use.
    pub fn set_indent(&mut self, indent: i32) {
        self.indent = Some(indent);
    }

    /// Whether the [Indent](Self::indent) attribute is set.
    pub fn test_indent(&self) -> bool {
        self.indent.is_some()
    }

    /// Clear the [Indent](Self::indent) attribute.
    pub fn clear_indent(&mut self) {
        self.indent = None;
    }

    /// The `ReportLevel` attribute: which conditions met while reading or
    /// writing an object are reported.
    ///
    /// Default: [`ReportLevel::Changes`].
    ///
    /// The conditions it selects are reported as warnings or as errors, as
    /// [Strict](Self::strict) decides.
    /// [`ReportLevel`] describes the values.
    ///
    /// The NativeChannel and the [`FitsChan`] report every condition they
    /// meet at [`ReportLevel::Changes`], so that and the levels above it
    /// select the same conditions; a [`MocChan`] reports none.
    /// A [`StcsChan`] reading a description reports a property it replaces
    /// or ignores at [`ReportLevel::Changes`], a default it assumes at
    /// [`ReportLevel::Defaults`], and the replacement of the time scales
    /// `TDT`, `ET` and `IAT` by their synonyms `TT` and `TAI` at
    /// [`ReportLevel::All`].
    /// A FitsChan's conditions are those its
    /// [Warnings](crate::fitschan::FitsChan::warning_conditions) attribute
    /// selects; with [`ReportLevel::None`] their `ASTWARN` cards are still
    /// stored.
    ///
    /// Other conditions stop a read altogether, and are always errors.
    ///
    /// [`FitsChan`]: crate::fitschan::FitsChan
    #[doc(alias = "ReportLevel")]
    pub fn report_level(&self) -> ReportLevel {
        self.report_level_value().into()
    }

    /// Set the [ReportLevel](Self::report_level) attribute.
    pub fn set_report_level(&mut self, level: ReportLevel) {
        self.set_report_level_value(level as i32);
    }

    /// The integer ReportLevel has in an attribute string and a dump, which
    /// is the one it was given there.
    // C: channel.c `GetReportLevel` and `SetReportLevel`, which keep any
    // integer, where `SetFull` keeps its sign alone.
    pub(crate) fn report_level_value(&self) -> i32 {
        self.report_level.unwrap_or(ReportLevel::default() as i32)
    }

    /// Set the integer [`report_level_value`](Self::report_level_value)
    /// gives.
    pub(crate) fn set_report_level_value(&mut self, level: i32) {
        self.report_level = Some(level);
    }

    /// Whether the [ReportLevel](Self::report_level) attribute is set.
    pub fn test_report_level(&self) -> bool {
        self.report_level.is_some()
    }

    /// Clear the [ReportLevel](Self::report_level) attribute.
    pub fn clear_report_level(&mut self) {
        self.report_level = None;
    }
}

/// Provides the lines of text a Channel reads.
///
/// A Channel asks its source for one line at a time, and an implementation
/// connects it to wherever the text is held, such as a file, a database or
/// a network connection; [`StringSource`] and [`FileSource`] are ready-made
/// ones.
/// Any data the source needs, such as an open file, belongs in the type
/// that implements it.
///
/// A Channel and its clones share one source, so it must be `Send` for the
/// Channel to be.
pub trait Source: Send {
    /// Return the next line of text, without its line terminator, or `None`
    /// when there are no more lines.
    fn read_line(&mut self) -> Option<String>;
}

/// Receives the lines of text a Channel writes.
///
/// A Channel passes its sink one line at a time, and an implementation
/// delivers each to wherever the text is to be kept; [`StringSink`] and
/// [`FileSink`] are ready-made ones.
/// Any data the sink needs belongs in the type that implements it.
///
/// A Channel and its clones share one sink, so it must be `Send` for the
/// Channel to be.
pub trait Sink: Send {
    /// Accept one line of output text, which has no line terminator.
    fn write_line(&mut self, line: &str);
}

/// Reads AST objects from text and writes them as text.
///
/// Writing an object to a Channel makes a textual description of it, and
/// reading from a Channel makes a new object from such a description.
/// A Channel reads its text from a [`Source`] and writes it to a [`Sink`].
/// Each kind of Channel has its own form of text:
///
/// - [`NativeChannel`]: AST's native text format, for any object.
/// - [`FitsChan`](crate::fitschan::FitsChan): FITS header cards.
/// - [`MocChan`]: the string and JSON serializations of the IVOA MOC
///   recommendation, for a [`Moc`](crate::regions::Moc).
///
/// Every Channel has the attributes of [`ChannelConfig`], which
/// [`config`](Self::config) and [`config_mut`](Self::config_mut) give.
pub trait Channel {
    /// Read the next object from the Channel.
    ///
    /// The class of the object returned depends on the text read, so is not
    /// known in advance.
    /// `Ok(None)` means there are no more objects to read.
    ///
    /// - A [`NativeChannel`] reads the lines of one object from its source
    ///   and leaves the rest for the next read; with
    ///   [Skip](ChannelConfig::skip) set, other lines before the object are
    ///   passed over.
    /// - A [`FitsChan`] reads the object from its cards, and a successful
    ///   read removes the cards it used; [`FitsChan`] says which cards a
    ///   read uses and what one that fails leaves.
    /// - A [`MocChan`] reads all of the rest of its source as the text of
    ///   one [`Moc`](crate::regions::Moc), which it normalizes, and sets its
    ///   [MocFormat](MocChan::moc_format) to the serialization it found; it
    ///   never returns `Ok(None)`.
    ///
    /// The warnings of the previous read or write are discarded first, and
    /// [`warnings`](Self::warnings) gives those of this one.
    ///
    /// # Errors
    ///
    /// For a NativeChannel:
    ///
    /// - [`ErrorCode::Badin`] if a line cannot be interpreted while Skip is
    ///   not set, an object does not start with a `Begin` line, the classes
    ///   in a description are out of order, the `End` line that should
    ///   follow the last class's data is missing, or Strict is set and an
    ///   item is not recognized.
    /// - [`ErrorCode::Eochn`] if the text ends within a class's data.
    /// - [`ErrorCode::Lderr`] if an object's `End` line comes before the
    ///   data of all of its classes.
    /// - [`ErrorCode::Ocluk`] if an object's class is unknown.
    /// - Passes on the error of making the object from its description.
    ///
    /// For a MocChan, [`ErrorCode::Inmoc`] if the text is empty or is not a
    /// MOC.
    ///
    /// For a FitsChan, passes on the error of reading its source or of
    /// making the object from its cards in the chosen encoding.
    ///
    /// [`FitsChan`]: crate::fitschan::FitsChan
    /// [`ErrorCode::Badin`]: crate::error::ErrorCode::Badin
    /// [`ErrorCode::Eochn`]: crate::error::ErrorCode::Eochn
    /// [`ErrorCode::Lderr`]: crate::error::ErrorCode::Lderr
    /// [`ErrorCode::Ocluk`]: crate::error::ErrorCode::Ocluk
    /// [`ErrorCode::Inmoc`]: crate::error::ErrorCode::Inmoc
    #[doc(alias = "astRead")]
    fn read(&mut self) -> AstResult<Option<AnyObject>>;

    /// Write an object to the Channel, after any objects written to it
    /// before.
    ///
    /// Returns the number of objects written: 1 normally, and 0 when the
    /// Channel's form of text cannot describe the object.
    /// That is an ordinary answer rather than an error: a FrameSet whose
    /// Mapping has no adequate linear approximation cannot be written as a
    /// FITS-WCS header, for instance.
    ///
    /// - A [`NativeChannel`] can describe any object, and passes the text to
    ///   its sink.
    /// - A [`FitsChan`] adds the cards that describe the object to those it
    ///   holds; they reach the sink only when the FitsChan is dropped or
    ///   [`write_fits`](crate::fitschan::FitsChan::write_fits) is called.
    ///   Setting the `NAXIS1`, `NAXIS2`, ... keywords first can help a write
    ///   in an encoding other than `NATIVE` succeed.
    /// - A [`MocChan`] writes only a [`Moc`](crate::regions::Moc), in the
    ///   serialization its [MocFormat](MocChan::moc_format) names, in lines
    ///   of at most [MocLineLen](MocChan::moc_line_len) characters.
    ///
    /// The warnings of the previous read or write are discarded first, and
    /// [`warnings`](Self::warnings) gives those of this one.
    ///
    /// # Errors
    ///
    /// - For a MocChan, [`ErrorCode::Smbuf`] if MocLineLen is too short to
    ///   hold a value, and the other errors of
    ///   [`Moc::get_moc_text`](crate::regions::Moc::get_moc_text).
    /// - Passes on the error of describing the object or, for a FitsChan,
    ///   of reading its source.
    ///
    /// [`FitsChan`]: crate::fitschan::FitsChan
    /// [`ErrorCode::Smbuf`]: crate::error::ErrorCode::Smbuf
    // C's `astWrite` likewise returns a count rather than reporting an error
    // for an object its encoding cannot describe.
    #[doc(alias = "astWrite")]
    fn write(&mut self, obj: &AnyObject) -> AstResult<usize>;

    /// Make `transform` available to the IntraMaps this Channel reads, which
    /// find their transformation by name.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Mritf`] if another transformation is already registered
    /// here under the same name.
    ///
    /// # See also
    ///
    /// `astIntraReg`, which registers a transformation for the whole
    /// process; here each Channel holds its own registrations.
    ///
    /// [`ErrorCode::Mritf`]: crate::error::ErrorCode::Mritf
    fn register_intra(&mut self, transform: Arc<dyn IntraTransform>) -> AstResult<()>;

    /// The texts of the warnings from the most recent read or write, in the
    /// order they were issued.
    ///
    /// These are the warnings [`warnings`](Self::warnings) returns as a
    /// [`KeyMap`].
    fn warning_texts(&self) -> &[String];

    /// The warnings from the most recent read or write, as a [`KeyMap`], or
    /// `None` if there were none.
    ///
    /// A warning reports a condition that does not stop the read or write
    /// but may leave the object read or written different from the original
    /// in some respect; a more significant difference is an error instead.
    /// The [ReportLevel](ChannelConfig::report_level) attribute selects the
    /// conditions that are reported, and the [Strict](ChannelConfig::strict)
    /// attribute makes them errors rather than warnings.
    ///
    /// - A [`NativeChannel`] warns of an item it does not recognize in an
    ///   object's description, which it ignores.
    /// - A [`FitsChan`] warns of the conditions its
    ///   [Warnings](crate::fitschan::FitsChan::warning_conditions) attribute
    ///   names.
    /// - A [`MocChan`] issues no warnings.
    /// - A [`StcsChan`] warns, when reading, of what AST cannot represent
    ///   exactly and replaces or ignores: a reference position other than
    ///   the topocenter for a time or sky frame, an unsupported time scale,
    ///   space frame or spectral reference position, an error range, a
    ///   velocity sub-phrase, units given for a redshift, an unsupported
    ///   redshift Doppler definition, and
    ///   a missing time scale, space frame, reference position or Doppler
    ///   definition, each with the default used.
    ///   When writing, it warns of an object it cannot write (one that is not
    ///   a Region or KeyMap, a KeyMap with nothing to write, or a Region STC-S
    ///   has no shape for, such as a NullRegion that is not negated), of a
    ///   Region whose limits, center, radius or other values are undefined,
    ///   of axes it cannot classify or has too many of, and of systems, time
    ///   scales, units and properties STC-S does not support.
    /// - An [`XmlChan`] warns, when reading an STC-X document, of what it
    ///   ignores or replaces with a default, such as an element of which
    ///   only the first is used, a reference spheroid or a missing Equinox.
    ///
    /// The keys are `Warning_1`, `Warning_2`, ... in the order the warnings
    /// were issued, and each value is the text of one warning.
    /// A new KeyMap is made at each call.
    ///
    /// [`FitsChan`]: crate::fitschan::FitsChan
    // StcsChan's warnings are the astAddWarning calls of stcschan.c's
    // reader (ReadProps, Read and their helpers) and writer (Write,
    // WriteRegion, GetRegionProps), ported in stcschan/read.rs and write.rs.
    #[doc(alias = "astWarnings")]
    fn warnings(&self) -> Option<KeyMap> {
        let texts = self.warning_texts();
        if texts.is_empty() {
            return None;
        }
        let mut map = KeyMap::with_size_guess(texts.len());
        for (i, text) in texts.iter().enumerate() {
            // C passes a single-space comment (`astMapPut0C(result, key,
            // (this->warnings)[i], " ")`), which its dump layer then treats as
            // absent; pass None so the Rust dump matches. C's `astWarnings`
            // also makes a new KeyMap at each call from the Channel's list of
            // texts.
            map.put_0c(&format!("Warning_{}", i + 1), text, None)
                .expect("Warning_<n> keys are valid and distinct");
        }
        Some(map)
    }

    /// The Channel's attributes.
    fn config(&self) -> &ChannelConfig;

    /// The Channel's attributes, to change.
    fn config_mut(&mut self) -> &mut ChannelConfig;
}

#[cfg(test)]
mod config_tests {
    use super::{ChannelConfig, Full};

    #[test]
    fn xmlchan_defaults_are_the_c_defaults() {
        let config = ChannelConfig::xmlchan();
        assert!(!config.comment());
        assert_eq!(config.full(), Full::Minimal);
        assert_eq!(config.indent(), 0);
        assert!(!config.skip());
        assert!(!config.test_comment());
    }

    #[test]
    fn a_set_comment_overrides_the_class_default() {
        let mut config = ChannelConfig::xmlchan();
        config.set_comment(true);
        assert!(config.comment());
        config.clear_comment();
        assert!(!config.comment());
        assert!(ChannelConfig::default().comment());
    }

    #[test]
    fn indent_defaults_to_three_for_a_channel() {
        assert_eq!(ChannelConfig::default().indent(), 3);
        assert_eq!(ChannelConfig::fitschan().indent(), 3);
        assert!(!ChannelConfig::default().test_indent());
    }

    #[test]
    fn indent_defaults_to_zero_for_an_stcschan() {
        let mut config = ChannelConfig::stcschan();
        assert_eq!(config.indent(), 0);
        assert!(!config.test_indent());
        config.set_indent(2);
        assert_eq!(config.indent(), 2);
        config.clear_indent();
        assert_eq!(config.indent(), 0);
    }
}
