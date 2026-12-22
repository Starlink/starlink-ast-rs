// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Library-wide constants.

/// The AST "bad value" sentinel.
///
/// Used to mark undefined or out-of-bounds coordinate values in outputs.
/// Inputs to transform functions also accept `f64::NAN`; outputs always
/// use this value.
///
/// # See also
///
/// - `AST__BAD`, the C constant with the same value.
pub const BAD_VALUE: f64 = -f64::MAX;

/// The name and version of the AST release this library implements, such as
/// `"ast 9.6.0"`.
///
/// It names the generator in a Moc's FITS header (`MOCTOOL`).
///
/// # See also
///
/// - `astVersion`, which gives the same version as one integer,
///   major × 1,000,000 + minor × 1,000 + release.
// The C build's `PACKAGE_STRING`, from `version.number` in that release.
#[doc(alias = "astVersion")]
pub const PACKAGE_STRING: &str = "ast 9.6.0";

/// The largest number of inputs or outputs a Mapping, or axes a Frame, may
/// have.
///
/// A constructor given more, or a dump that describes more, fails with
/// `ErrorCode::Badni`, `ErrorCode::Badno` or `ErrorCode::Naxin`.
///
/// # See also
///
/// - `AST__MXAXES`, the C constant with the same value.
pub const MXAXES: usize = 65536;

/// The deepest an Object may be nested inside others in a Native dump.
///
/// A dump that nests Objects deeper fails to read with `ErrorCode::Lderr`,
/// rather than overflowing the stack of the recursive reader.
/// The C library has no such limit.
pub const MAX_NATIVE_NESTING: usize = 130;

/// The deepest an element may be nested inside others in a document read by
/// an [`XmlChan`](crate::XmlChan), counting the elements that wrap the
/// Objects.
///
/// It is one more than [`MAX_NATIVE_NESTING`], as each Object is an element
/// and the values of the innermost are elements inside it, so Objects nested
/// to that limit read.
/// A document that nests elements deeper fails to read with
/// `ErrorCode::Lderr`, rather than overflowing the stack of the recursive
/// reader.
/// The C library has no such limit.
pub const MAX_XML_NESTING: usize = MAX_NATIVE_NESTING + 1;

/// The deepest the mappings and sequences of a YAML document read by a
/// [`YamlChan`](crate::YamlChan) may nest, counting the top-level mapping.
///
/// It is the same as [`MAX_XML_NESTING`], one more than
/// [`MAX_NATIVE_NESTING`].
/// A document that nests deeper fails to read with `ErrorCode::Yaml`, rather
/// than recursing without bound.
/// So does one whose aliases would place a copy deeper.
/// A tree this deep is read, copied and dropped within 512 KiB of stack in an
/// unoptimized build.
/// The C library has no such limit.
pub const MAX_YAML_NESTING: usize = MAX_NATIVE_NESTING + 1;

/// The deepest a Mapping that a [`YamlChan`](crate::YamlChan) read builds
/// may nest, counting a Mapping that holds no other as 1 and a CmpMap or
/// TranMap as one more than its deeper component.
///
/// A read that would build a Mapping nested deeper fails with
/// `ErrorCode::Yaml`, and so does one whose own simplification of a Mapping
/// would give one nested deeper.
/// It is one less than [`MAX_NATIVE_NESTING`]: a Native dump nests each
/// component of a Mapping as an Object inside it, and the FrameSet a read
/// gives holds each Mapping between two of its Frames the same way, so the
/// Objects of that FrameSet nest no deeper than a Native dump may.
/// The limit is on each of those Mappings, not on the Mapping
/// [`FrameSet::mapping`](crate::frames::FrameSet::mapping) joins from
/// several of them, and not on what simplifying a Mapping later gives (see
/// [`MAX_YAML_MAPPINGS`]).
/// The largest documents within this limit, [`MAX_YAML_MAPPINGS`] and
/// [`MAX_YAML_NESTING`] that have been measured are read, and the FrameSet's
/// Mapping simplified, copied, dropped and written to a Native dump, within
/// 497 KiB of stack in an unoptimized build on macOS aarch64, 15 KiB less
/// than half of a 1 MiB thread stack; reading the dump back needs 1235 KiB.
/// Those figures are measured, not derived, and other platforms and
/// compilers differ.
/// The C library has no such limit.
pub const MAX_YAML_MAPPING_NESTING: usize = MAX_NATIVE_NESTING - 1;

/// The deepest the ASDF transforms written by a [`YamlChan`](crate::YamlChan)
/// may nest, counted as the nested calls of its writer of a Mapping.
///
/// A Mapping that holds no other is one level, and a CmpMap one more than
/// its deeper component; a TranMap is the level of its forward Mapping,
/// whose transform is its own, and its inverse Mapping is a level below.
/// Some Mappings are written with Mappings of their own inside them, each a
/// level deeper: a PermMap or PolyMap with an inverse holds a copy of
/// itself, inverted, as its custom inverse, a WinMap of one axis holds a
/// ZoomMap and a ShiftMap, and a WcsMap of three or more axes holds a
/// UnitMap, a PermMap and ZoomMaps of all its axes, three levels below its
/// own for three axes and one more for each further axis.
/// A ShiftMap or ZoomMap of several axes is written as a `concatenate` of a
/// Mapping of its first axis and a Mapping of the rest, a level for each
/// axis, a WinMap likewise a level for each two axes, and a PermMap that
/// alternates between inputs and constants a level for each run.
/// A Mapping whose levels would be more than this fails to write with
/// `ErrorCode::Yaml` and nothing written.
///
/// A CmpMap holding a sequence of Mappings written as one transform is
/// written as a chain of the Mappings it applies, a level for each, however
/// shallow the CmpMap.
///
/// It is three more than [`MAX_YAML_MAPPING_NESTING`], the three levels a
/// WcsMap of three axes adds below its own.
/// That does not make every Mapping a [`YamlChan`](crate::YamlChan) read
/// builds writable: a read builds no WcsMap of three axes, and it builds
/// Mappings written with more levels than they nest, such as the PermMap of
/// a `remap_axes` that drops inputs, the Mapping of a `constant` of three or
/// more inputs, and the ZoomMap, ShiftMap or WinMap an `affine` of many axes
/// simplifies to, which deep in a chain nested to that limit pass this one.
/// The deepest Mappings this limit admits, of each of the shapes above, have
/// their tree built, emitted and dropped, and are themselves dropped, within
/// 512 KiB of stack, half of a 1 MiB thread stack, in an unoptimized build
/// on macOS aarch64: about 3.3 KiB a level for a CmpMap, the most of any
/// shape, 434 KiB for the deepest chain of CmpMaps, and 449 KiB for the
/// deepest chains ending in a Mapping written with levels below its own.
/// Those figures are measured, not derived, and other platforms and
/// compilers differ.
///
/// The levels counted here are not those [`MAX_YAML_NESTING`] counts, so a
/// document written within this limit can nest more deeply than a read
/// admits, and is not read back: each transform is two YAML levels or more
/// (a `compose` holds its `forward` sequence), and a FrameSet adds four
/// above the transforms of its steps, so a chain of `compose`s within this
/// limit can nest about 268 YAML levels, where a read admits 131, enough
/// for 63 nested `compose`s.
/// A read costs about 3.3 KiB of stack a YAML level in an unoptimized build
/// on macOS aarch64, 483 KiB for 63 nested `compose`s, so the reader cannot
/// admit the writer's deepest documents within 512 KiB as it is.
/// The C library has no such limit.
pub const MAX_YAML_WRITE_NESTING: usize = MAX_YAML_MAPPING_NESTING + 3;

/// The deepest the transform of a GWCS step written by a
/// [`YamlChan`](crate::YamlChan) may nest once simplified, counted as
/// levels of ASDF objects: 1 for a transform that holds no other object.
///
/// A step's transform is that of its Mapping, with a scaling between
/// degrees and radians before it if the step's Frame is a SkyFrame and
/// after it if the next step's Frame is, and the write simplifies it as the
/// C library does: the `compose`s it holds are flattened into the list of
/// transforms they apply in series, scalings are cancelled against each
/// other or merged into the transforms beside them, identities removed, and
/// if anything changed the list is joined again as a chain of `compose`s, a
/// level for each transform.
/// The chain can nest far more deeply than the Mapping: a CmpMap of a few
/// levels that combines a few hundred Mappings in series becomes a chain of
/// a few hundred levels.
/// A FrameSet a step of which would simplify to a transform nesting more
/// deeply than this fails to write with `ErrorCode::Yaml` and nothing
/// written, before the transform is made.
///
/// It is six more than [`MAX_YAML_WRITE_NESTING`]: the transforms written
/// for the Mappings that limit admits nest, as measured, up to four levels
/// more than their calls of the writer of a Mapping (the coefficients of a
/// `polynomial` in the custom inverse of a PolyMap deepest in a chain), and
/// a step adds a level for each of its two scalings.
/// A step whose transform the simplification leaves as it is is never
/// refused by this limit.
/// The deepest transform this limit admits, in a FrameSet, is built,
/// emitted and dropped within 512 KiB of stack in an unoptimized build on
/// macOS aarch64, as for [`MAX_YAML_WRITE_NESTING`].
/// The C library has no such limit.
pub const MAX_YAML_WRITE_STEP_DEPTH: usize = MAX_YAML_WRITE_NESTING + 6;

/// The most coefficients the table of a `polynomial` or `ortho_polynomial`
/// written by a [`YamlChan`](crate::YamlChan) may hold.
///
/// A PolyMap or ChebyMap of one or two inputs is written with a table of
/// every power of its inputs up to the highest it uses, one row for each
/// power of the first input and one column for each power of the second, so
/// a single term with a large power asks for a table of that many rows.
/// An output whose table would hold more than this fails to write with
/// `ErrorCode::Yaml` and nothing written, before the table is made, rather
/// than allocating, or overflowing the size of, a table of up to 2^128
/// coefficients.
/// A table this large is written as about 25 MB of text.
/// The C library holds powers as `int` and has no other limit: it reports
/// `AST__NOMEM` when it cannot allocate the table.
// C: yamlchan.c makes the table with `astCalloc`.
pub const MAX_YAML_WRITE_POLYNOMIAL_VALUES: usize = 1_000_000;

/// The most Mappings that hold no other a Mapping that a
/// [`YamlChan`](crate::YamlChan) read builds may combine.
///
/// A CmpMap or TranMap holds exactly two Mappings, so a Mapping that
/// combines `n` Mappings holding no other has at most `n - 1` CmpMaps and
/// TranMaps on any path from it to one of them, and nests at most `n` deep
/// as [`MAX_YAML_MAPPING_NESTING`] counts. Simplifying it can flatten it and
/// rebuild it as a chain of the `n`, which nests exactly `n` deep.
/// So this is [`MAX_YAML_MAPPING_NESTING`]: a simplification that adds no
/// Mappings leaves the Mapping nested within that limit, however it
/// rearranges it.
/// A simplification can add Mappings: a linear PolyMap becomes a MatrixMap
/// and a ShiftMap, and a WinMap beside a parallel CmpMap is split among the
/// CmpMap's components.
/// A read that would build a Mapping combining more, or whose own
/// simplification of a Mapping would give one combining more, fails with
/// `ErrorCode::Yaml`; a later simplification by the caller can give one that
/// combines more.
/// The C library has no such limit.
pub const MAX_YAML_MAPPINGS: usize = MAX_YAML_MAPPING_NESTING;

/// The most axes a frame read by a [`YamlChan`](crate::YamlChan) may take
/// from its `naxes` property or from the transform it follows or precedes.
///
/// A GWCS frame that lists no axis names, units, physical types or axis
/// order has as many axes as its `naxes` gives, or failing that as the
/// transform beside it gives, and either can be up to [`MXAXES`] from a
/// single value, such as the `n_dims` of an `identity`.
/// A frame whose axes would number more fails to read with
/// `ErrorCode::Yaml` before it is made, rather than allocating a Frame of
/// tens of thousands of axes for each step.
/// The read simplifies the transform beside a frame, counting each of its
/// inputs and each of its outputs against [`MAX_YAML_SIMPLIFIED_VALUES`], so
/// a transform of more than half that many axes is refused anyway, and this
/// limit refuses no document with such a transform that would otherwise be
/// read.
/// A frame that lists its axis properties may have any number of axes.
/// The C library has no such limit.
pub const MAX_YAML_FRAME_AXES: usize = MAX_YAML_SIMPLIFIED_VALUES / 2;

/// The most a [`YamlChan`](crate::YamlChan) read may give the simplifications
/// it makes, counted in values.
///
/// A read simplifies each `concatenate`, `affine` and `fitswcs_imaging` it
/// reads, the domain and window of an `ortho_polynomial` or `polynomial`,
/// and the Mapping of each step, as the C library does.
/// Each simplification counts every value of the transform or step the
/// Mapping is read from, as [`MAX_YAML_COPIED_VALUES`] counts values, and
/// every input and output of each Mapping in it that holds no other.
/// A `concatenate` nested in another is simplified again as part of it, and
/// a transform that YAML aliases name is read, and simplified, once for each
/// alias, so the work grows as the product of the nesting and the aliases
/// while the document grows as their sum.
/// A read whose simplifications would count more fails with
/// `ErrorCode::Yaml`, before the simplification that would exceed it is
/// made.
/// The count is deterministic: it depends on the document alone.
/// The C library has no such limit, and makes the same simplifications.
pub const MAX_YAML_SIMPLIFIED_VALUES: usize = 20_000;

/// The most values the anchors and aliases of a YAML document read by a
/// [`YamlChan`](crate::YamlChan) may copy between them.
///
/// Each element of a vector counts as a value, as does each entry of a
/// mapping, and a copied mapping counts every value it holds, however deeply.
/// An anchor copies the value it names once that value has been read, and an
/// alias copies the anchor's copy.
/// A document whose anchors and aliases copy more fails to read with
/// `ErrorCode::Yaml`, rather than growing exponentially when its anchors
/// alias one another.
/// The C library has no such limit, and makes the same copies.
pub const MAX_YAML_COPIED_VALUES: usize = 100_000;

/// The deepest a MathMap expression may nest parentheses, function
/// arguments, unary operators and the right operands of `**`.
///
/// An expression nested deeper fails with `ErrorCode::Miopa`, rather than
/// overflowing the stack of the recursive parser.
/// The C library has no such limit, as its parser does not recurse.
pub const MAX_EXPRESSION_NESTING: usize = 100;

/// The deepest compound regions (`Union`, `Intersection`, `Difference` and
/// `Not`) may nest in an STC-S description.
///
/// A description that nests them deeper fails to read with
/// `ErrorCode::Badin`, rather than overflowing the stack of the recursive
/// reader.
/// The C library has no such limit.
pub const MAX_STCS_NESTING: usize = 100;

/// The deepest a units string may nest, counting each parenthesis, function
/// and operator that splits it.
///
/// A units string nested deeper fails with `ErrorCode::Badun` wherever it
/// is used, rather than overflowing the stack of the recursive parser.
/// The C library has no such limit.
pub const MAX_UNIT_NESTING: usize = 100;
