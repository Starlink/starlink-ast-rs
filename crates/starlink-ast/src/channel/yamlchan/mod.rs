// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! [`YamlChan`] — a Channel that reads and writes Objects as YAML.
//!
//! YAML does not define a way to store coordinate systems or
//! transformations, so a YamlChan reads and writes the YAML of a schema that
//! does: the [`YamlEncoding`] attribute names it.
//! The ASDF schemas of the Space Telescope Science Institute, which GWCS
//! uses to describe the WCS of an ASDF file, are the one a YamlChan reads
//! and writes.
//! The AST Native format, the other value of the attribute, is written and
//! read for any Object (see "Writing the NATIVE encoding" and "Reading the
//! NATIVE encoding").
//!
//! # Reading ASDF
//!
//! A read gives the [`FrameSet`](crate::frames::FrameSet) that the first
//! GWCS `wcs` object of the document describes.
//! The `wcs` must be an entry of the document's top-level mapping, or an
//! element of an entry that is a sequence of mappings; one nested deeper is
//! not found, and a document with none fails with [`ErrorCode::Notmp`].
//! The frames of the `wcs` steps become the Frames of the FrameSet, and the
//! transforms between them its Mappings.
//! A read stops as soon as the first mapping tagged as a GWCS `wcs` has been
//! read, wherever it is in the document: nothing after it is read, neither
//! the rest of the YAML nor the binary blocks an ASDF file holds after its
//! YAML.
//! A document with no such mapping is read to its end.
//!
//! ```
//! use starlink_ast::frames::Frame;
//! use starlink_ast::mappings::Mapping;
//! use starlink_ast::{AnyObject, Channel, YamlChan};
//!
//! let text = "\
//! %YAML 1.1
//! %TAG ! tag:stsci.edu:asdf/
//! --- !core/asdf-1.1.0
//! wcs: !<tag:stsci.edu:gwcs/wcs-1.4.0>
//!   name: detector-to-sky
//!   steps:
//!   - !<tag:stsci.edu:gwcs/step-1.3.0>
//!     frame: !<tag:stsci.edu:gwcs/frame2d-1.2.0>
//!       axes_names: [x, y]
//!       name: detector
//!     transform: !transform/identity-1.2.0 {n_dims: 2}
//!   - !<tag:stsci.edu:gwcs/step-1.3.0>
//!     frame: !<tag:stsci.edu:gwcs/celestial_frame-1.2.0>
//!       axis_physical_types: [pos.eq.ra, pos.eq.dec]
//!       reference_frame: !<tag:astropy.org:astropy/coordinates/frames/icrs-1.1.0>
//!         frame_attributes: {}
//!       unit: [deg, deg]
//!     transform: null
//! ...
//! ";
//!
//! let mut channel = YamlChan::from_string(text);
//! let Some(AnyObject::FrameSet(wcs)) = channel.read()? else {
//!     panic!("the document describes a FrameSet");
//! };
//! assert_eq!(Frame::id(&wcs), "detector-to-sky");
//! // The celestial frame is in radians, so the degrees of the document are
//! // converted.
//! let (lon, lat) = wcs.tran2(&[180.0], &[45.0], true)?;
//! assert!((lon[0] - std::f64::consts::PI).abs() < 1e-12);
//! assert!((lat[0] - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
//! # Ok::<(), starlink_ast::error::AstError>(())
//! ```
//!
//! The ASDF a YamlChan reads is restricted, as it is in the C library:
//!
//! - The `spectral_frame`, `temporal_frame` and `composite_frame` classes are
//!   not read.
//! - The celestial frames read are `icrs`, `fk4`, `fk4noeterms`, `fk5`,
//!   `galactic`, `supergalactic`, `altaz`, and `barycentricmeanecliptic` or
//!   `ecliptic`, each a SkyFrame; any other frame is a basic Frame.
//! - Earth locations must be on the WGS84 ellipsoid, and times in one of the
//!   formats `iso`, `byear`, `jyear`, `jd` and `mjd`.
//! - The transforms read are `identity`, `scale`, `multiplyscale`,
//!   `remap_axes`, `shift`, `compose`, `concatenate`, `constant`,
//!   `fix_inputs`, `affine`, `rotate2d`, `rotate_sequence_3d`, `rotate3d`,
//!   `linear1d`, `ortho_polynomial`, `planar2d`,
//!   `polynomial` and `spherical_cartesian`, and every sky projection.
//! - A `divide` or `fitswcs_imaging` transform, which AST has no Mapping
//!   for, is read as Mappings that do the same: a `divide` as its two
//!   transforms applied to copies of the inputs and their outputs divided
//!   pair by pair, and a `fitswcs_imaging` as the shift, matrices, sky
//!   projection and rotation of the FITS-WCS celestial transformation,
//!   simplified, with the Ident `fitswcs_imaging`.
//!   Each Mapping keeps the transform's description in its associated
//!   KeyMap, the copies of a `divide`'s two transforms counting towards the
//!   limits on the Mappings a read builds.
//! - An `ortho_polynomial` is read as a Chebyshev polynomial whatever its
//!   `polynomial_type`: a Legendre or Hermite polynomial is read, without an
//!   error, as the Chebyshev polynomial with the same coefficients, as in the
//!   C library.
//!
//! An ASDF document that does not fit these, or the schemas, fails with
//! [`ErrorCode::Basdf`] or [`ErrorCode::Byaml`], and text that is not YAML
//! with [`ErrorCode::Lyaml`], each with the C library's message.
//!
//! # Writing ASDF
//!
//! A write gives the ASDF document that describes the Object, byte for byte
//! as the C library built with libyaml writes it, and returns 1; for an
//! Object ASDF cannot describe it writes nothing and returns 0, and so it
//! does for an Object that is not a Mapping, such as a KeyMap.
//!
//! - A FrameSet is written under the root key `wcs` as a GWCS `wcs` of the
//!   Frames on the path from its base Frame to its current Frame, each a
//!   `step` holding the Frame and the transform of the Mapping to the next
//!   Frame, the last holding the Frame alone.
//!   The `wcs` is named with an empty string, as the C library names it.
//!   A Frame off the path is not written.
//! - A Frame that is not a FrameSet is written under the root key `frame`.
//!   A SkyFrame is a `celestial_frame` in degrees, named by its System in
//!   lower case, with the astropy reference frame of its System (`icrs`,
//!   `fk4`, `fk4noeterms`, `fk5`, `galactic`, `supergalactic`,
//!   `barycentricmeanecliptic` or `altaz`) holding its equinox, epoch and
//!   observatory position as that reference frame has them; a SkyFrame of
//!   the J2000, GAPPT, HELIOECLIPTIC or UNKNOWN System, which astropy has
//!   no reference frame for, cannot be written.
//!   A basic Frame is a `frame2d`, or a `frame` of any other number of
//!   axes, named by its Domain in lower case, with its Symbols as the axis
//!   names, its Units as the units and its Labels as the physical types, each
//!   if any axis has it set, an axis whose Symbol or Label is not set being
//!   given its own default; a `frame` with none of them set gives its number
//!   of axes as `naxes`.
//!   Any other Frame, such as a SpecFrame, CmpFrame or Region, cannot be
//!   written, and nor can a FrameSet with one on that path.
//! - A Mapping that is not a Frame is written under the root key
//!   `transform` as the ASDF transform that describes it.
//!   The Mappings ASDF holds are the CmpMap, TranMap, UnitMap, ZoomMap,
//!   ShiftMap, WinMap, a MatrixMap of two inputs and outputs that has a
//!   matrix in the direction it is applied in, PermMap, a
//!   PolyMap or ChebyMap of at most two inputs and outputs, a WcsMap whose
//!   projection ASDF has, and SphMap, and the Mappings a read makes for a
//!   `divide` or `fitswcs_imaging`; a CmpMap applying in series a MatrixMap
//!   and a ShiftMap, a SphMap, MatrixMap and SphMap, or the Mappings a read
//!   makes for a `divide`, is one `affine`, `rotate3d` or `divide`.
//!   A Mapping that holds a Mapping of any other class cannot be written,
//!   and nor can a MatrixMap whose matrix holds a bad value standing for the
//!   reciprocal of a zero in its other direction, which ASDF cannot
//!   describe.
//!
//! The transform of a step from a SkyFrame starts with a scaling from
//! degrees to radians, and that of a step to a SkyFrame ends with one from
//! radians to degrees; the transform is then simplified as the C library
//! simplifies it, which cancels such scalings against each other, merges
//! them into a `scale`, `affine` or `concatenate` beside them, and into its
//! custom inverse, and removes `identity` transforms; a scaling or an
//! `identity` that has a custom inverse of its own is kept.
//! The `name` of each transform is the Mapping's ID, or with
//! [PreserveName](YamlChan::preserve_name) set its Ident.
//! A write changes nothing in the Object it writes, so writing an Object
//! twice gives the same document.
//!
//! The document written for a FrameSet reads back as a FrameSet that
//! transforms points as the one written does, to the last few bits: the
//! write merges and simplifies Mappings, each step rounding once more, and
//! for a FrameSet from fine pixels to the sky the inverse magnifies that by
//! the reciprocal of the pixel scale.
//! Two kinds of document written are not read back.
//! A read finds only a `wcs`, so the document written for a Frame or a
//! Mapping that is not a FrameSet is refused with
//! [`ErrorCode::Notmp`], as in the C
//! library.
//! And a FrameSet whose transforms nest more deeply than a read admits, such
//! as a chain of more than about 60 Mappings in series, is refused with
//! [`ErrorCode::Yaml`], where the C library
//! reads it (see "Limits").
//!
//! ```
//! use starlink_ast::frames::{BasicFrameBuilder, FrameRef, FrameSet, SkyFrame, SkySystem};
//! use starlink_ast::mappings::{Mapping, ShiftMap, ZoomMap};
//! use starlink_ast::{AnyObject, Channel, YamlChan};
//!
//! let map = ZoomMap::new(1, 2.0)?.then(Box::new(ShiftMap::new([1.5])?))?;
//! let mut channel = YamlChan::with_string_sink();
//! assert_eq!(channel.write(&AnyObject::CmpMap(map))?, 1);
//! let text = channel.into_string();
//! assert!(text.starts_with("#ASDF 1.0.0\n%YAML 1.1\n"));
//! assert!(text.contains("transform: !transform/compose-1.2.0\n"));
//!
//! // Pixel coordinates to ICRS, through a scaling to radians.
//! let pixel = BasicFrameBuilder::new(2).domain("PIXEL").build()?;
//! let mut wcs = FrameSet::new(Box::new(pixel));
//! let to_radians = ZoomMap::new(2, 1e-4)?;
//! wcs.add_frame(FrameRef::Base, Box::new(to_radians), Box::new(SkyFrame::new(SkySystem::Icrs)))?;
//! let mut channel = YamlChan::with_string_sink();
//! assert_eq!(channel.write(&AnyObject::FrameSet(wcs))?, 1);
//! let text = channel.into_string();
//! assert!(text.contains("wcs: !<tag:stsci.edu:gwcs/wcs-1.0.0>\n"));
//! assert!(text.contains("frame: !<tag:stsci.edu:gwcs/celestial_frame-1.0.0>\n"));
//! # Ok::<(), starlink_ast::error::AstError>(())
//! ```
//!
//! # Writing the NATIVE encoding
//!
//! In the NATIVE encoding a write gives the description of any Object that a
//! Native dump holds, as YAML, byte for byte as the C library built with
//! libyaml writes it, and returns 1.
//! The document's one mapping holds the Object under its class name, as a
//! mapping tagged with the class, under a `%TAG` directive that gives `!` for
//! `tag:starlink.ac.uk:ast/`; each item of the dump is an entry, each nested
//! Object a tagged mapping under its item's name, and each `IsA` marker an
//! `IsA` entry.
//! Strings are quoted and numbers plain, a double written with every
//! significant digit.
//! As in a Native dump, an infinite value is written though a read refuses
//! it, and negative zero is written as zero.
//! YAML has no comments, so a default value a Native dump writes as a
//! comment is not written, and the [Comment](ChannelConfig::comment)
//! attribute has no effect; [Full](ChannelConfig::full) decides which `IsA`
//! entries are written, as it does in a Native dump.
//! The write changes nothing in the Object.
//! Each write is a YAML document of its own, so a sink that is to be read
//! back holds one Object's document: as in the C library, a read of a
//! stream of several documents fails, and so does each read after it,
//! where a [`NativeChannel`](super::NativeChannel) reads several Objects
//! one after another.
//!
//! ```
//! use starlink_ast::mappings::ZoomMap;
//! use starlink_ast::{AnyObject, Channel, YamlChan, YamlEncoding};
//!
//! let mut channel = YamlChan::with_string_sink();
//! channel.set_yaml_encoding(YamlEncoding::Native);
//! assert_eq!(channel.write(&AnyObject::ZoomMap(ZoomMap::new(2, 0.5)?))?, 1);
//! assert_eq!(
//!     channel.into_string(),
//!     "%YAML 1.1\n\
//!      %TAG ! tag:starlink.ac.uk:ast/\n\
//!      ---\n\
//!      ZoomMap: !ZoomMap\n  \
//!        Nin: 2\n  \
//!        IsA: Mapping\n  \
//!        Zoom: 0.5\n\
//!      ...\n"
//! );
//! # Ok::<(), starlink_ast::error::AstError>(())
//! ```
//!
//! # Reading the NATIVE encoding
//!
//! In the NATIVE encoding a read gives the Object of the first entry of the
//! document's top-level mapping that is a mapping tagged with an AST class,
//! or an element of an entry that is a sequence of mappings; entries before
//! it that are not such mappings are passed over, and a document with none
//! fails with [`ErrorCode::Notmp`].
//! A document whose tags are AST tags is read in this encoding when
//! [YamlEncoding](YamlChan::yaml_encoding) is not set, and the read sets it.
//!
//! The entries of a tagged mapping are the items of a Native dump, read as
//! a [`NativeChannel`](super::NativeChannel) reads them, with the same
//! errors and the same [warnings](Channel::warning_texts) for items no
//! loader reads: each `IsA` entry ends the items of a class, an entry whose
//! value is a mapping tagged with an AST class is a nested Object, and any
//! other is an item read from its text.
//! Item names are read without regard to case.
//! A quoted scalar's text is the text the document writes, so a string that
//! looks like a number keeps its text and a number written quoted is still
//! read as the number; a plain scalar's is its value as a Native dump
//! writes it, a plain `.nan` reading as a bad value and `.inf` refused as
//! it is in a Native dump.
//! A mapping or sequence where an item's value is expected that is not
//! tagged with an AST class fails with [`ErrorCode::Badin`].
//!
//! A [`NativeChannel`](super::NativeChannel) reads the whole description of
//! an Object before any class loads its part of it, where the C library
//! loads each class's part as the read reaches it, and a NATIVE read shares
//! that reader.
//! So the errors and warnings are the C library's for a document with one
//! fault, but for one with more than one the error reported can be another
//! of them; and when a class fails to load after a nested Object has been
//! read, the warnings for the items that nested Object left, which the C
//! library has already given, are not given.
//!
//! ```
//! use starlink_ast::{AnyObject, Channel, YamlChan, YamlEncoding};
//!
//! let text = "\
//! %YAML 1.1
//! %TAG ! tag:starlink.ac.uk:ast/
//! ---
//! ZoomMap: !ZoomMap
//!   Nin: 2
//!   IsA: Mapping
//!   Zoom: 0.5
//! ...
//! ";
//! let mut channel = YamlChan::from_string(text);
//! let Some(AnyObject::ZoomMap(zoom)) = channel.read()? else {
//!     panic!("the document describes a ZoomMap");
//! };
//! assert_eq!(zoom.zoom(), 0.5);
//! assert_eq!(channel.yaml_encoding(), YamlEncoding::Native);
//! # Ok::<(), starlink_ast::error::AstError>(())
//! ```
//!
//! # Limits
//!
//! A document is read recursively, so a read refuses with
//! [`ErrorCode::Yaml`] a document that goes beyond the limits of the
//! [`constants`](crate::constants) module, which the C library does not have:
//! [`MAX_YAML_NESTING`](crate::constants::MAX_YAML_NESTING) for the nesting
//! of the YAML itself,
//! [`MAX_YAML_COPIED_VALUES`](crate::constants::MAX_YAML_COPIED_VALUES) for
//! the values its anchors and aliases copy, and
//! [`MAX_YAML_MAPPING_NESTING`](crate::constants::MAX_YAML_MAPPING_NESTING)
//! and [`MAX_YAML_MAPPINGS`](crate::constants::MAX_YAML_MAPPINGS) for the
//! Mappings it builds.
//!
//! Two more limits bound the time and memory a small document can cost.
//! A read simplifies some of the Mappings it builds, as the C library does,
//! and a transform nested in others or named by several YAML aliases is
//! simplified again for each, so the work can grow as a product while the
//! document grows as a sum:
//! [`MAX_YAML_SIMPLIFIED_VALUES`](crate::constants::MAX_YAML_SIMPLIFIED_VALUES)
//! bounds what the simplifications of one read are given.
//! A frame that lists no axis properties takes its axes from its transform,
//! and [`MAX_YAML_FRAME_AXES`](crate::constants::MAX_YAML_FRAME_AXES) bounds
//! how many it may take.
//! Both are counts that depend on the document alone, so a document that is
//! read is read on every platform.
//!
//! A NATIVE document nests one level deeper than the Objects it holds, for
//! its top-level mapping, so Objects nested as deeply as a Native dump may
//! hold them
//! ([`MAX_NATIVE_NESTING`](crate::constants::MAX_NATIVE_NESTING)) are read,
//! and Objects nested more deeply, which a NATIVE write writes as a Native
//! write does, are refused on reading with [`ErrorCode::Yaml`] by
//! [`MAX_YAML_NESTING`](crate::constants::MAX_YAML_NESTING).
//!
//! A Mapping is written recursively too, so a write refuses with
//! [`ErrorCode::Yaml`] a Mapping whose transforms would nest more deeply
//! than [`MAX_YAML_WRITE_NESTING`](crate::constants::MAX_YAML_WRITE_NESTING),
//! before anything is written.
//! A Mapping with many axes counts too, since the C library writes, for
//! instance, a ShiftMap of `n` axes as `n` shifts each in a `concatenate`
//! inside the last, and so does a sequence of Mappings written as one
//! transform among others in a CmpMap, which is written as a chain of all
//! the Mappings the CmpMap applies.
//! So a Mapping nested within
//! [`MAX_YAML_MAPPING_NESTING`](crate::constants::MAX_YAML_MAPPING_NESTING),
//! the limit on the Mappings a read builds, can still be refused, as the
//! documentation of the write limit describes.
//! The same limit applies to the Mapping of each step of a FrameSet, and the
//! simplification of a step's transform, which can turn a CmpMap of a few
//! levels into a chain of a level for each Mapping it combines, is refused
//! with [`ErrorCode::Yaml`] if the transform would nest more deeply than
//! [`MAX_YAML_WRITE_STEP_DEPTH`](crate::constants::MAX_YAML_WRITE_STEP_DEPTH).
//! A PolyMap or ChebyMap whose `polynomial` table of coefficients would hold
//! more than
//! [`MAX_YAML_WRITE_POLYNOMIAL_VALUES`](crate::constants::MAX_YAML_WRITE_POLYNOMIAL_VALUES)
//! values is refused with [`ErrorCode::Yaml`] too.
//! Nothing is written when a write is refused.
//!
//! The write limits count transforms and the read limit counts YAML levels,
//! of which a transform takes two or more, so a document a write gives can
//! nest more deeply than a read admits: a chain of more than about 60
//! Mappings in series, written as nested `compose`s, is written but not read
//! back, where the C library reads it (see
//! [`MAX_YAML_WRITE_NESTING`](crate::constants::MAX_YAML_WRITE_NESTING)).
//!
//! # Attributes
//!
//! - [YamlEncoding](YamlChan::yaml_encoding): the system by which Objects are
//!   formatted as YAML, a [`YamlEncoding`].
//!   Unless it is set, it is the one that the last read found.
//! - [VerboseRead](YamlChan::verbose_read): whether a read echoes the YAML it
//!   reads.
//!   Default: false.
//! - [PreserveName](YamlChan::preserve_name): whether a read stores the `name`
//!   of each ASDF transform as the `Ident` of the Mapping it makes, rather
//!   than as its `ID`, and whether a write takes each `name` from the
//!   `Ident` of the Mapping or FrameSet it writes, rather than from its `ID`.
//!   Default: false.
//!
//! A YamlChan's [`Indent`](ChannelConfig::indent) defaults to 2;
//! [`YamlChan::set_indent`] accepts only the values 1 to 10 and reports any
//! other value as [`ErrorCode::Atser`].
//!
//! A file that is not UTF-8 is read through a [`FileSource`] with each byte
//! sequence that is not valid UTF-8 replaced by U+FFFD, where the C library
//! refuses the file with [`ErrorCode::Lyaml`].
//!
//! # The state of a read
//!
//! Reading YAML builds a tree of [`KeyMap`]s from it, and the
//! state that building needs belongs to one read, not to the YamlChan: the
//! values of the YAML anchors met so far, whether the WCS has been read, and
//! the encoding the tags read so far indicate.
//! It is held in a value made at the start of the read and dropped at its end,
//! so no read sees what an earlier one left.
//! Only the encoding outlives the read, as the value an unset
//! [YamlEncoding](YamlChan::yaml_encoding) takes.
//! An anchor keeps a copy of the value it names and an alias stores a copy of
//! that copy, as in the C library.
//!
//! # See also
//!
//! `astYamlChan`.

// C: yamlchan.c. The attributes are :21345-21506, Dump :21518 and the
// loader :22239; `GetIndent` is :1378 and `SetIndent` :1926.
//
// C keeps the state of a read in YamlChan fields that `Read` (:1715) resets:
// `anchors`, `gotwcs` and `defenc`. The port holds them in `tree::ReadState`
// (`anchors`, `got_wcs`, `default_encoding`), which lives for one read, and
// keeps only `defenc`'s lasting role on the YamlChan, as `default_encoding`.
// C's `astMapCopyEntry` copies the KeyMaps an anchored or aliased entry holds
// with `astCopy` (keymap.c `CopyMapEntry`), and so does the port, bounded by
// `constants::MAX_YAML_COPIED_VALUES`.

use std::io;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;

mod asdf;
mod emit;
mod events;
mod native;
mod tree;

use super::base::ChannelBase;
use super::source_sink::{FileSink, FileSource};
use super::{Channel, ChannelConfig, Sink, Source};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::KeyMap;
use crate::mappings::IntraTransform;
use crate::serial::{AnyObject, Node, Serializable, any_object_to_node};

/// The values of the [YamlEncoding](YamlChan::yaml_encoding) attribute of a
/// [`YamlChan`]: the systems by which an Object is formatted as YAML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YamlEncoding {
    /// The ASDF schemas of the Space Telescope Science Institute, which
    /// GWCS uses: a FrameSet, a Frame or a Mapping, for other software to
    /// read.
    Asdf,
    /// The AST Native format: the Native dump of any Object, as YAML, which
    /// reads back to an Object with the same Native dump.
    /// As in a Native dump, an infinite value is written but cannot be read
    /// back, and negative zero is written as zero.
    Native,
}

impl YamlEncoding {
    /// The name of the encoding in a Native dump.
    fn name(self) -> &'static str {
        match self {
            YamlEncoding::Asdf => "ASDF",
            YamlEncoding::Native => "NATIVE",
        }
    }

    /// The encoding a Native dump names, matched without regard to case;
    /// `None` for any other name.
    // C: yamlchan.c `FindString` (:1186), which compares with `Ustrcmp`,
    // upper-casing both strings.
    fn from_name(name: &str) -> Option<Self> {
        [YamlEncoding::Asdf, YamlEncoding::Native]
            .into_iter()
            .find(|e| e.name().eq_ignore_ascii_case(name))
    }
}

impl FromStr for YamlEncoding {
    type Err = AstError;

    /// The encoding named by `text`, `asdf` or `native` in any case.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Badat`] for any other text.
    // C: yamlchan.c `SetAttrib` (:1902-1915). C's attribute-string setter
    // also accepts any leading abbreviation of a name, the empty string
    // meaning ASDF, because it compares only as many characters as the text
    // has (`Ustrncmp`); the attribute-strings layer must port that rule when
    // it covers this class.
    fn from_str(text: &str) -> AstResult<Self> {
        Self::from_name(text).ok_or_else(|| {
            AstError::new(
                ErrorCode::Badat,
                format!(
                    "astSet(YamlChan): Unknown YAML encoding '{text}' requested for a YamlChan."
                ),
            )
        })
    }
}

/// A [`Channel`] that reads and writes Objects as YAML.
///
/// See the [module documentation](self) for what it reads and writes, its
/// limits and its attributes.
///
/// The text is read from a [source](Self::set_source) and written to a
/// [sink](Self::set_sink).
/// [`from_string`](Self::from_string) and
/// [`with_string_sink`](Self::with_string_sink) read from and write to a
/// string, and [`from_file`](Self::from_file) and [`to_file`](Self::to_file)
/// read from and write to a file.
///
/// A YamlChan is saved in the Native encoding with its attributes, as any
/// Object is.
// C: the YamlChan class (yamlchan.c).
#[derive(Debug, Clone)]
pub struct YamlChan {
    base: ChannelBase,
    yaml_encoding: Option<YamlEncoding>,
    /// The encoding an unset YamlEncoding takes, which follows the last read.
    // C: YamlChan `defenc`.
    pub(super) default_encoding: Option<YamlEncoding>,
    verbose_read: Option<bool>,
    preserve_name: Option<bool>,
}

impl Default for YamlChan {
    fn default() -> Self {
        Self::new()
    }
}

impl YamlChan {
    /// Create a YamlChan with no source or sink, and every attribute unset.
    ///
    /// Its `Indent` attribute defaults to 2.
    #[doc(alias = "astYamlChan")]
    pub fn new() -> Self {
        let mut base = ChannelBase::default();
        base.config = ChannelConfig::yamlchan();
        Self {
            base,
            yaml_encoding: None,
            default_encoding: None,
            verbose_read: None,
            preserve_name: None,
        }
    }

    /// Create a `YamlChan` that reads from the given in-memory string, one
    /// line at a time.
    pub fn from_string(text: &str) -> Self {
        let mut chan = Self::new();
        let config = std::mem::take(&mut chan.base.config);
        chan.base = ChannelBase::with_string_source(text);
        chan.base.config = config;
        chan
    }

    /// Create a `YamlChan` with an internal [`StringSink`](super::StringSink)
    /// for writing; see [`into_string`](Self::into_string).
    pub fn with_string_sink() -> Self {
        let mut chan = Self::new();
        let config = std::mem::take(&mut chan.base.config);
        chan.base = ChannelBase::with_string_sink();
        chan.base.config = config;
        chan
    }

    /// Create a `YamlChan` that reads from the file at `path`.
    ///
    /// # Errors
    ///
    /// Passes on the I/O error of opening the file.
    pub fn from_file(path: &Path) -> io::Result<Self> {
        let mut ch = Self::new();
        ch.set_source(Box::new(FileSource::open(path)?));
        Ok(ch)
    }

    /// Create a `YamlChan` that writes to the file at `path`, replacing any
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
    /// YamlChan reads, or `None` when unset.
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

    /// The SinkFile attribute: the name of a text file to which the YamlChan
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

    /// The Ident attribute: a permanent string identifying this YamlChan.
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

    /// The ID attribute: a string identifying this YamlChan, which the library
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

    /// Set the [Indent](ChannelConfig::indent) attribute, which for a
    /// YamlChan must be 1 to 10.
    ///
    /// This is the checked setter for a YamlChan.
    /// `config_mut().set_indent` stores any value without the check, as the
    /// library itself does when it loads a YamlChan from a dump.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Atser`] for a value outside 1 to 10; Indent is left as
    /// it was.
    // C: yamlchan.c `SetIndent` (:1926-1966), which overrides the Channel
    // setter.
    pub fn set_indent(&mut self, indent: i32) -> AstResult<()> {
        if !(1..=10).contains(&indent) {
            return Err(AstError::new(
                ErrorCode::Atser,
                format!(
                    "astSetIndent(YamlChan): Supplied Indent value ({indent}) is illegal for a \
                     YamlChan."
                ),
            )
            .with_context("Indent must be in the range 1 to 10 inclusive."));
        }
        self.base.config.set_indent(indent);
        Ok(())
    }

    /// The `YamlEncoding` attribute: the system by which Objects are
    /// formatted as YAML; see [`YamlEncoding`].
    ///
    /// Default: the encoding the last read found, and ASDF before any read
    /// has found one.
    #[doc(alias = "YamlEncoding")]
    pub fn yaml_encoding(&self) -> YamlEncoding {
        self.yaml_encoding
            .or(self.default_encoding)
            .unwrap_or(YamlEncoding::Asdf)
    }

    /// Set the [YamlEncoding](Self::yaml_encoding) attribute.
    pub fn set_yaml_encoding(&mut self, encoding: YamlEncoding) {
        self.yaml_encoding = Some(encoding);
    }

    /// Whether the [YamlEncoding](Self::yaml_encoding) attribute is set.
    pub fn test_yaml_encoding(&self) -> bool {
        self.yaml_encoding.is_some()
    }

    /// Clear the [YamlEncoding](Self::yaml_encoding) attribute.
    pub fn clear_yaml_encoding(&mut self) {
        self.yaml_encoding = None;
    }

    /// The `VerboseRead` attribute: whether a read echoes the YAML text it
    /// reads, to help locate syntax errors.
    ///
    /// Default: false.
    #[doc(alias = "VerboseRead")]
    pub fn verbose_read(&self) -> bool {
        self.verbose_read.unwrap_or(false)
    }

    /// Set the [VerboseRead](Self::verbose_read) attribute.
    pub fn set_verbose_read(&mut self, verbose: bool) {
        self.verbose_read = Some(verbose);
    }

    /// Whether the [VerboseRead](Self::verbose_read) attribute is set.
    pub fn test_verbose_read(&self) -> bool {
        self.verbose_read.is_some()
    }

    /// Clear the [VerboseRead](Self::verbose_read) attribute.
    pub fn clear_verbose_read(&mut self) {
        self.verbose_read = None;
    }

    /// The `PreserveName` attribute: whether a read stores the `name` of each
    /// ASDF transform as the `Ident` of the Mapping it makes, rather than as
    /// its `ID`.
    /// A Mapping whose `Ident` is set cannot be simplified.
    ///
    /// On writing, it says where each `name` comes from: the `Ident` of the
    /// Mapping or FrameSet written when it is set, its `ID` otherwise, so a
    /// document read and written with the same setting keeps its names.
    ///
    /// Default: false.
    #[doc(alias = "PreserveName")]
    pub fn preserve_name(&self) -> bool {
        self.preserve_name.unwrap_or(false)
    }

    /// Set the [PreserveName](Self::preserve_name) attribute.
    pub fn set_preserve_name(&mut self, preserve: bool) {
        self.preserve_name = Some(preserve);
    }

    /// Whether the [PreserveName](Self::preserve_name) attribute is set.
    pub fn test_preserve_name(&self) -> bool {
        self.preserve_name.is_some()
    }

    /// Clear the [PreserveName](Self::preserve_name) attribute.
    pub fn clear_preserve_name(&mut self) {
        self.preserve_name = None;
    }
}

/// The lines of the text a YamlChan reads, for the event layer.
struct ChannelLines<'a>(&'a ChannelBase);

impl events::LineSource for ChannelLines<'_> {
    fn read_line(&mut self) -> Option<String> {
        self.0.read_line("YamlChan")
    }
}

/// An error of a read with the code `code`, its message `text` after the
/// prefix every message of a read has.
fn read_error(code: ErrorCode, text: &str) -> AstError {
    AstError::new(code, format!("astRead(YamlChan): {text}"))
}

impl YamlChan {
    /// Read the KeyMap tree of the next document and make an Object from
    /// it.
    // C: Read (:1715), then the encoding rule of YamlToAst (:21216).
    fn read_object(&mut self) -> AstResult<AnyObject> {
        let mut state = tree::ReadState::new();
        let values = {
            let mut lines = ChannelLines(&self.base);
            let mut events = events::EventReader::new(&mut lines, self.verbose_read());
            tree::read_values(&mut events, &mut state)
        };
        self.default_encoding = state.default_encoding;
        let values = values?;

        // An unset YamlEncoding is set to the encoding the tags indicated;
        // C's setter refuses its unknown encoding, which a document with no
        // recognized tag leaves.
        let enc = match self.yaml_encoding {
            Some(enc) => enc,
            None => {
                let enc = self.default_encoding.ok_or_else(|| {
                    AstError::new(
                        ErrorCode::Badat,
                        "astSetYamlEncoding: Unknown YAML formatting system -1 supplied.",
                    )
                })?;
                self.yaml_encoding = Some(enc);
                enc
            }
        };
        let mut reader = asdf::AsdfReader::new(self.preserve_name());
        let base = &mut self.base;
        let mut native = |km: &KeyMap| native::read::read_native(base, km);
        asdf::yaml_to_ast(&mut reader, &values, enc, &mut native)
    }

    /// Write `obj` as one document, in the encoding YamlEncoding names.
    // C: Write (:2319), without the flush of the SinkFile. In the NATIVE
    // encoding (:2386-2411) every Object is written. In the ASDF encoding
    // (:2413-2445) C writes nothing for an Object that is not a Mapping, and
    // otherwise tests for a FrameSet, then a Frame (a Region is one), then a
    // Mapping.
    fn write_object(&mut self, obj: &AnyObject) -> AstResult<usize> {
        if self.yaml_encoding() == YamlEncoding::Native {
            let node = any_object_to_node(obj)?;
            return native::write::write_native_document(&mut self.base, &node);
        }
        let indent = self.base.config.indent();
        let preserve_name = self.preserve_name();
        if let Some(frame) = obj.as_frame() {
            return asdf::write_frame_document(&mut self.base, indent, preserve_name, frame);
        }
        let Some(map) = obj.as_mapping() else {
            return Ok(0);
        };
        asdf::write_mapping_document(&mut self.base, indent, preserve_name, map)
    }
}

impl Channel for YamlChan {
    /// Read the Object the next YAML document describes: for the ASDF
    /// encoding, the FrameSet of the first GWCS `wcs` object among the
    /// entries of the document's top-level mapping; for the NATIVE encoding,
    /// the Object of the first of them tagged with an AST class (see the
    /// [module documentation](crate::channel::yamlchan#reading-the-native-encoding)).
    ///
    /// In the ASDF encoding reading stops at the end of the `wcs` object, so
    /// nothing after it is read.
    /// If [YamlEncoding](YamlChan::yaml_encoding) is not set, the read sets
    /// it to the encoding the document's tags indicate.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Lyaml`] if the text is not YAML, and
    ///   [`ErrorCode::Yaml`] if it is not a single document whose top level
    ///   is a mapping, or nests deeper than
    ///   [`MAX_YAML_NESTING`](crate::constants::MAX_YAML_NESTING).
    /// - [`ErrorCode::Badat`] if no tag of the document indicates an
    ///   encoding and YamlEncoding is not set.
    /// - [`ErrorCode::Notmp`] if the document holds no `wcs` object, or in
    ///   the NATIVE encoding no Object, where one is looked for.
    /// - [`ErrorCode::Basdf`] and [`ErrorCode::Byaml`] for ASDF the reader
    ///   cannot use, such as an unsupported version or a missing property.
    /// - [`ErrorCode::Yaml`] for ASDF beyond the other limits of the
    ///   [module documentation](crate::channel::yamlchan#limits).
    /// - In the NATIVE encoding, the errors a [`NativeChannel`](super::NativeChannel)
    ///   gives reading a Native dump, and [`ErrorCode::Badin`] for an item
    ///   whose value is a mapping or sequence not tagged with an AST class,
    ///   each followed by a message that the error occurred reading a native
    ///   AST Object.
    ///   These are the C library's errors for a document with one fault; for
    ///   one with more, the error reported can be another of them, as the
    ///   [module documentation](crate::channel::yamlchan#reading-the-native-encoding)
    ///   describes.
    // C: yamlchan.c `Read` (:1715) and `YamlToAst` (:21216).
    fn read(&mut self) -> AstResult<Option<AnyObject>> {
        // C: channel.c `astRead_` clears the warnings of the last read.
        self.base.warnings.clear();
        self.base.take_read_error()?;
        let result = self.read_object();
        self.base.take_read_error()?;
        result.map(Some)
    }

    /// Write `obj` as one YAML document in the encoding
    /// [YamlEncoding](YamlChan::yaml_encoding) names.
    ///
    /// In the ASDF encoding a FrameSet is written as a GWCS `wcs` under the
    /// root key `wcs`, any other Frame as a GWCS frame under the root key
    /// `frame`, and any other Mapping as an ASDF transform under the root key
    /// `transform`; see the
    /// [module documentation](crate::channel::yamlchan#writing-asdf).
    /// Gives 1 if the document was written, and 0, with nothing written, if
    /// `obj` is not a Mapping or ASDF cannot describe it.
    ///
    /// In the NATIVE encoding any Object is written, as the
    /// [module documentation](crate::channel::yamlchan#writing-the-native-encoding)
    /// describes, and the write gives 1.
    /// Each write is a document of its own, and a read of a stream of more
    /// than one document fails, so a sink to be read back holds one Object.
    ///
    /// The write changes nothing in `obj`.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Yaml`] for a Mapping, or the transform of a step of a
    ///   FrameSet, beyond the limits of the
    ///   [module documentation](crate::channel::yamlchan#limits), in the
    ///   ASDF encoding.
    /// - [`ErrorCode::Wrerr`] if the [SinkFile](YamlChan::set_sink_file) cannot
    ///   be opened, with nothing written. A failure to write a line to an
    ///   open SinkFile or to standard output is ignored, as in the C library.
    // C: yamlchan.c `Write` (:2319).
    fn write(&mut self, obj: &AnyObject) -> AstResult<usize> {
        let result = self.write_object(obj);
        self.base.flush();
        result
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

impl Serializable for YamlChan {
    fn class_name(&self) -> &'static str {
        "YamlChan"
    }

    // C: yamlchan.c `Dump` (:21518), after the Object and Channel parts.
    fn to_node(&self) -> AstResult<Node> {
        let mut node = Node::new("YamlChan");
        node.class_comment = Some("YAML I/O Channel".to_string());
        self.base.write_parts(&mut node, false)?;
        let verbose = self.verbose_read();
        node.write_int(
            "VerboseRead",
            self.test_verbose_read(),
            false,
            i64::from(verbose),
            if verbose {
                "Echo YAML as it is read"
            } else {
                "Do not echo YAML as it is read"
            },
        );
        let preserve = self.preserve_name();
        node.write_int(
            "PreserveName",
            self.test_preserve_name(),
            false,
            i64::from(preserve),
            if preserve {
                "Store ASDF 'name' as AST 'Ident'"
            } else {
                "Store ASDF 'name' as AST 'Id'"
            },
        );
        node.write_string(
            "YamlEnc",
            self.test_yaml_encoding(),
            true,
            self.yaml_encoding().name(),
            "Encoding system",
        );
        Ok(node)
    }

    /// An `Indnt` is stored whatever its value, as C's Channel loader stores
    /// it with the Channel's own setter and not the YamlChan's check.
    /// A `YamlEnc` of exactly `UNKNOWN` leaves the encoding unset; otherwise
    /// it is `ASDF` or `NATIVE` in any case, and any other value fails the
    /// read with [`ErrorCode::Rderr`].
    // C: yamlchan.c `astLoadYamlChan` (:22239); the YamlEnc test is a
    // case-sensitive strcmp against "UNKNOWN" followed by `FindString`, whose
    // message names the class of the reading Channel (`astGetClass( channel
    // )`).
    fn from_node(node: &Node) -> AstResult<Self> {
        let mut ch = YamlChan::new();
        (ch.base.id, ch.base.ident) = super::base::read_parts(node, &mut ch.base.config);
        let part = node.section("YamlChan");
        // The two flags cannot be reached from text: `Dump` writes item names
        // of 11 and 12 characters and a Channel reads names of at most 8
        // (channel.c `MAX_NAME`), so C cannot read them back either.
        if let Some(v) = part.get_int_any_if_set("VerboseRead") {
            ch.verbose_read = Some(v != 0);
        }
        if let Some(v) = part.get_int_any_if_set("PreserveName") {
            ch.preserve_name = Some(v != 0);
        }
        if let Some(v) = part.get_string_if_set("YamlEnc")
            && v != "UNKNOWN"
        {
            ch.yaml_encoding = Some(YamlEncoding::from_name(&v).ok_or_else(|| {
                crate::serial::node::read_error_with_code(
                    ErrorCode::Rderr,
                    &format!("Illegal value '{v}' supplied for the YamlChan component 'YamlEnc'."),
                )
            })?);
        }
        Ok(ch)
    }
}

impl crate::keymap::assoc::HasAssocKeyMap for YamlChan {
    fn assoc_keymap_mut(&mut self) -> &mut crate::keymap::assoc::AssocKeyMap {
        &mut self.base.assoc
    }
}
