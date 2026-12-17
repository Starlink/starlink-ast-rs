// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The Objects an ASDF document describes, read from the tree of KeyMaps a
//! [`YamlChan`](super::YamlChan) read builds from it.
//!
//! The read looks for the first GWCS `wcs` object among the entries of the
//! top-level mapping, and among the elements of those that are sequences of
//! mappings, and makes a FrameSet from it.
//! A `wcs` nested deeper is not found.
//! Each ASDF transform becomes the Mapping of the class that reads it, named
//! by its `name` property: the Mapping's Ident with
//! [PreserveName](super::YamlChan::preserve_name) set, else its ID.

// C: yamlchan.c `YamlToAst` (:21216), `ReadTransform` (:11840) and
// `ReadIdentity` (:9177); the class tests and getters are in `class.rs`, the
// value readers in `values.rs`, the frames in `frames.rs` and the other
// transforms that hold no transform in `simple.rs`.
//
// C's readers carry on with the status set after an error, so that each
// error is followed by the context messages of the readers it passes through
// on its way out. The port returns at the first error, adding the same
// context; where C reports a second error that changes the status after a
// first, `report_after` gives the first's message the second's code.
//
// The readers of the transforms that hold others recurse once for each level
// a document nests them, so the frames they hold across that recursion are
// kept small: the work around each recursive call is in functions of its own,
// kept out of line, and their errors are passed on with `tri!`, since `?`
// holds several more temporaries in the frame of an unoptimized build.

/// `$e?`, holding fewer temporaries in the frame of an unoptimized build.
macro_rules! tri {
    ($e:expr) => {
        match $e {
            Ok(value) => value,
            Err(err) => return Err(err),
        }
    };
}

mod class;
mod compound;
mod frames;
mod proxies;
mod simple;
mod values;
mod write;

use super::tree::{SOURCE_TEXT, key_map_values};
use super::{YamlEncoding, read_error};
use crate::constants::{MAX_YAML_MAPPING_NESTING, MAX_YAML_MAPPINGS, MAX_YAML_SIMPLIFIED_VALUES};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::{AstType, KeyMap};
use crate::mappings::{ChebyMap, CmpMap, DynMapping, Mapping, PermMap, PolyMap, TranMap, UnitMap};
use crate::serial::AnyObject;
use crate::serial::mapping_class_name;

use simple::AngleUnit;

pub(super) use write::{write_frame_document, write_mapping_document};

use class::{
    AFFINE, COMPOSE, CONCATENATE, CONSTANT, ClassTest, DIVIDE, FITSWCS_IMAGING, FIX_INPUTS,
    IDENTITY, LINEAR1D, MULTIPLY_SCALE, ORTHO_POLYNOMIAL, PLANAR2D, POLYNOMIAL, REMAP_AXES,
    ROTATE_SEQUENCE_3D, ROTATE2D, ROTATE3D, SCALE, SHIFT, SPHERICAL_CARTESIAN, error_naming_class,
    get_asdf_class, get0_a, get0_c, get0_i, is_a, is_a_leaf, is_a_sky_projection,
};

/// Degrees to radians.
// C: AST__DD2R.
pub(super) const DD2R: f64 = std::f64::consts::PI / 180.0;

/// Radians to degrees.
// C: AST__DR2D.
pub(super) const DR2D: f64 = 180.0 / std::f64::consts::PI;

/// The most axes an array or a frame read from ASDF may have.
// C: MXDIM.
pub(super) const MXDIM: usize = 10;

/// The state of the readers through one read of a document.
// C: the YamlChan whose read calls the readers; of its attributes they use
// only PreserveName.
pub(in crate::channel::yamlchan) struct AsdfReader {
    /// Whether a transform's `name` becomes the Ident of its Mapping, rather
    /// than its ID.
    preserve_name: bool,
    /// What the read has given its simplifications so far, as
    /// [`AsdfReader::simplifying`] counts it.
    simplified: usize,
}

impl AsdfReader {
    /// The state at the start of a read, with `preserve_name` the
    /// PreserveName of the YamlChan.
    pub(in crate::channel::yamlchan) fn new(preserve_name: bool) -> Self {
        AsdfReader {
            preserve_name,
            simplified: 0,
        }
    }

    /// Count a simplification of `map`, read from `km`, the transform or the
    /// step that describes it, before it is made.
    ///
    /// The simplification counts every value of `km`, as the limit on the
    /// values anchors and aliases copy counts them, and every input and
    /// output of each Mapping in `map` that holds no other.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Yaml`] if the read's simplifications would then count
    /// more than [`MAX_YAML_SIMPLIFIED_VALUES`].
    // Port-only limit: C simplifies whatever the document makes it.
    pub(super) fn simplifying(&mut self, km: &KeyMap, map: &dyn Mapping) -> AstResult<()> {
        let fail = || {
            read_error(
                ErrorCode::Yaml,
                &format!(
                    "Transforms whose simplifications count more than \
                     {MAX_YAML_SIMPLIFIED_VALUES} values cannot be read."
                ),
            )
        };
        // `simplified` only grows by counts within the limit, so it never
        // exceeds it.
        let budget = MAX_YAML_SIMPLIFIED_VALUES - self.simplified;
        let values = key_map_values(km, budget);
        if values > budget {
            return Err(fail());
        }
        let count = values.saturating_add(leaf_axes(map));
        if count > budget {
            return Err(fail());
        }
        self.simplified += count;
        Ok(())
    }
}

/// The inputs and outputs of the Mappings in `map` that hold no other,
/// those [`Size::of`] counts, summed by a walk that does not recurse.
fn leaf_axes(map: &dyn Mapping) -> usize {
    let mut axes = 0_usize;
    let mut pending = vec![map];
    while let Some(m) = pending.pop() {
        if let Some(km) = m.mapping_flags().assoc.get() {
            pending.extend(km.objects().filter_map(AnyObject::as_mapping));
        }
        let any = m.as_any();
        let parts = if let Some(cmp) = any.downcast_ref::<CmpMap>() {
            cmp.decompose().0
        } else if let Some(tran) = any.downcast_ref::<TranMap>() {
            tran.decompose()
        } else {
            axes = axes.saturating_add(m.nin()).saturating_add(m.nout());
            continue;
        };
        pending.push(parts.map1);
        pending.push(parts.map2);
    }
    axes
}

/// How a Mapping is put together: how deep its Mappings nest, and how many
/// of them hold no other.
///
/// The Mappings held directly in the associated KeyMap of a Mapping count
/// as part of it, each two levels below the Mapping (the KeyMap is the level
/// between), since copying, dropping and dumping the Mapping walk them too:
/// a reader that keeps copies of its operands there, as `divide` does,
/// would otherwise double the Mappings a document can make at each level it
/// nests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Size {
    /// 1 for a Mapping that holds no other, and for a CmpMap or TranMap one
    /// more than its deepest component; at least two more than the deepest
    /// Mapping in its associated KeyMap.
    pub(super) depth: usize,
    /// The number of Mappings in it that hold no other, those in associated
    /// KeyMaps included.
    pub(super) count: usize,
}

impl Size {
    /// The size of a Mapping that holds no other.
    pub(super) const ONE: Size = Size { depth: 1, count: 1 };

    /// The size of `map`, found by a walk that does not recurse.
    ///
    /// It is given the Mappings the transform readers build, and the
    /// Mappings a caller gives a write.
    ///
    /// The walk looks inside CmpMaps and TranMaps only, so it counts a
    /// SwitchMap, RateMap or SelectorMap as one Mapping that holds no other,
    /// whatever it holds. That is exact for the readers: no transform reader
    /// builds one of those classes, and no simplification of the Mappings
    /// the readers build makes one, since the simplifier makes one only from
    /// a Mapping of the same class, and the only other code that makes one
    /// is a SpecFluxFrame's (a RateMap), which no ASDF frame becomes. It is
    /// exact for a write too, since the writers write none of those classes
    /// and do not look inside one.
    ///
    /// Of an associated KeyMap, the walk counts the Mappings held directly
    /// in it, not those in a KeyMap nested in it or inside a Frame or
    /// FrameSet it holds. That too is exact: only the readers set an
    /// associated KeyMap, and they store Mappings directly in it, and
    /// nothing else that could hold one.
    pub(super) fn of(map: &dyn Mapping) -> Self {
        let mut size = Size { depth: 0, count: 0 };
        let mut pending = vec![(map, 1)];
        while let Some((m, depth)) = pending.pop() {
            size.depth = size.depth.max(depth);
            if let Some(km) = m.mapping_flags().assoc.get() {
                for held in km.objects().filter_map(AnyObject::as_mapping) {
                    pending.push((held, depth + 2));
                }
            }
            let any = m.as_any();
            let parts = if let Some(cmp) = any.downcast_ref::<CmpMap>() {
                cmp.decompose().0
            } else if let Some(tran) = any.downcast_ref::<TranMap>() {
                tran.decompose()
            } else {
                size.count += 1;
                continue;
            };
            pending.push((parts.map1, depth + 1));
            pending.push((parts.map2, depth + 1));
        }
        size
    }

    /// The size of a Mapping of size `self` whose associated KeyMap holds
    /// Mappings of sizes `held`, checked.
    pub(super) fn holding(self, held: &[Size]) -> AstResult<Self> {
        held.iter()
            .fold(self, |size, h| Size {
                depth: size.depth.max(h.depth + 2),
                count: size.count + h.count,
            })
            .checked()
    }

    /// The size of a CmpMap or TranMap of Mappings of sizes `a` and `b`,
    /// checked.
    pub(super) fn wrap(a: Size, b: Size) -> AstResult<Self> {
        Size {
            depth: a.depth.max(b.depth) + 1,
            count: a.count + b.count,
        }
        .checked()
    }

    /// This size, if a read may build a Mapping of it.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Yaml`] if it nests deeper than
    /// [`MAX_YAML_MAPPING_NESTING`] or holds more than [`MAX_YAML_MAPPINGS`]
    /// Mappings that hold no other.
    // Port-only limits: C builds the Mapping whatever its size.
    pub(super) fn checked(self) -> AstResult<Self> {
        if self.depth > MAX_YAML_MAPPING_NESTING {
            return Err(read_error(
                ErrorCode::Yaml,
                &format!(
                    "Mappings nested more than {MAX_YAML_MAPPING_NESTING} deep cannot be read."
                ),
            ));
        }
        if self.count > MAX_YAML_MAPPINGS {
            return Err(read_error(
                ErrorCode::Yaml,
                &format!(
                    "A Mapping combining more than {MAX_YAML_MAPPINGS} Mappings cannot be read."
                ),
            ));
        }
        Ok(self)
    }
}

/// A Mapping a reader has built, with its size.
#[derive(Debug)]
pub(super) struct Nested {
    pub(super) map: DynMapping,
    pub(super) size: Size,
}

impl Nested {
    /// `map`, built without reading another transform, with its size.
    pub(super) fn leaf(map: DynMapping) -> AstResult<Self> {
        let size = Size::of(map.as_ref()).checked()?;
        Ok(Nested { map, size })
    }

    /// `map`, as a simplification of Mappings the read has checked gives
    /// it, with its size.
    pub(super) fn simplified(map: DynMapping) -> AstResult<Self> {
        Nested::leaf(map)
    }
}

/// [`Nested::leaf`] of a reader's result.
pub(super) fn leaf(map: AstResult<DynMapping>) -> AstResult<Nested> {
    Nested::leaf(map?)
}

/// The `int` C holds a count or a KeyMap entry's length in.
pub(super) fn c_int(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// The C `int` of an axis length of an array read from a document.
pub(super) fn c_dim(dim: usize) -> i32 {
    // The length is C's `int` sign-extended, so truncation recovers it.
    dim as u64 as i32
}

/// The error C's status ends with when, after `err`, it reports another
/// error with `code` and the full text `text`: `err`'s message, then its
/// context, then `text`, under `code`.
pub(super) fn report_after(err: AstError, code: ErrorCode, text: &str) -> AstError {
    let mut result = AstError::new(code, err.message());
    for line in err.context() {
        result = result.with_context(line.clone());
    }
    result.with_context(text)
}

/// Check that the mapping `km` is of the ASDF class `class`, failing as C's
/// readers fail when it is not: with [`ErrorCode::Byaml`] and `text(class
/// of km)`.
///
/// A class test that fails with an error of its own gives that error alone
/// if the class passed the test all the same (its name matches and its
/// version is refused); otherwise the error is followed by this one, naming
/// the class as C prints a null string.
// C: `if( !IsA( km, class ) ) astError( ... GetAsdfClass( km ) )`, at the
// start of each reader.
pub(super) fn expect_class(
    km: &KeyMap,
    class: &str,
    text: impl Fn(&str) -> String,
) -> AstResult<()> {
    match is_a(km, class) {
        Ok(true) => Ok(()),
        Ok(false) => Err(error_naming_class(km, ErrorCode::Byaml, text)),
        Err(e) if e.passed => Err(e.err),
        Err(e) => Err(report_after(
            e.err,
            ErrorCode::Byaml,
            &format!("astRead(YamlChan): {}", text(class::NULL_TEXT)),
        )),
    }
}

/// The Object the KeyMap tree `km` of a document describes in the encoding
/// `enc`: for ASDF, the FrameSet of the first GWCS `wcs` among the entries
/// of the top-level mapping; for NATIVE, the Object `native` reads from the
/// first such entry that it gives one for.
///
/// # Errors
///
/// - [`ErrorCode::Notmp`] if no entry gives an Object.
/// - The errors of the class tests, of reading the `wcs`, and of `native`.
// C: YamlToAst (:21216), after it has settled the encoding.
pub(super) fn yaml_to_ast(
    r: &mut AsdfReader,
    km: &KeyMap,
    enc: YamlEncoding,
    native: &mut dyn FnMut(&KeyMap) -> AstResult<Option<AnyObject>>,
) -> AstResult<AnyObject> {
    // C asks the KeyMap for each key by its index; the keys are taken here
    // once, in the order that gives, since each such request sorts them all.
    // The entry holding the texts of the quoted scalars is not an Object of
    // the document.
    for key in km.sorted_keys() {
        if km.map_type(&key)? != AstType::Object || key == SOURCE_TEXT {
            continue;
        }
        let Some((_, subkms)) = km.entry_view(&key) else {
            continue;
        };
        for subkm in subkms {
            match enc {
                YamlEncoding::Asdf => {
                    if is_a(subkm, "wcs")? {
                        return Ok(AnyObject::FrameSet(frames::read_wcs(r, subkm)?));
                    }
                }
                // C: `ReadNative` (:9395).
                YamlEncoding::Native => {
                    if let Some(obj) = native(subkm)? {
                        return Ok(obj);
                    }
                }
            }
        }
    }
    Err(read_error(
        ErrorCode::Notmp,
        "No suitable object was found in the supplied YAML text",
    ))
}

/// A reader of one class of ASDF transform.
type TransformReader = fn(&mut AsdfReader, &KeyMap) -> AstResult<Nested>;

/// The transform classes other than the sky projections, in the order the
/// reader tests them, each with its reader.
// C: the chain of class tests in ReadTransform (:11840), after
// IsASkyProjection.
const TRANSFORM_READERS: &[(&ClassTest, TransformReader)] = &[
    (&IDENTITY, |_, km| leaf(read_identity(km))),
    (&SCALE, |_, km| leaf(simple::read_scale(km))),
    (&MULTIPLY_SCALE, |_, km| {
        leaf(simple::read_multiply_scale(km))
    }),
    (&REMAP_AXES, |_, km| leaf(simple::read_remap_axes(km))),
    (&SHIFT, |_, km| leaf(simple::read_shift(km))),
    (&COMPOSE, compound::read_compose),
    (&CONCATENATE, compound::read_concatenate),
    (&CONSTANT, |_, km| leaf(simple::read_constant(km))),
    (&DIVIDE, proxies::read_divide),
    (&FIX_INPUTS, compound::read_fix_inputs),
    (&AFFINE, |r, km| leaf(simple::read_affine(r, km))),
    (&ROTATE2D, |_, km| leaf(simple::read_rotate2d(km))),
    (&ROTATE_SEQUENCE_3D, |_, km| {
        leaf(simple::read_rotate_sequence_3d(km))
    }),
    (&ROTATE3D, |_, km| leaf(simple::read_rotate3d(km))),
    (&LINEAR1D, |_, km| leaf(simple::read_linear1d(km))),
    (&ORTHO_POLYNOMIAL, |r, km| {
        leaf(compound::read_ortho_polynomial(r, km))
    }),
    (&PLANAR2D, |_, km| leaf(simple::read_planar2d(km))),
    (&POLYNOMIAL, |r, km| leaf(compound::read_polynomial(r, km))),
    (&SPHERICAL_CARTESIAN, |_, km| {
        leaf(simple::read_spherical_cartesian(km))
    }),
    (&FITSWCS_IMAGING, |r, km| {
        leaf(proxies::read_fitswcs_imaging(r, km))
    }),
];

/// The Mapping the ASDF transform `km` describes, named by its `name`.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if `km` is not a transform the reader knows.
/// - [`ErrorCode::Yaml`] if the Mapping would nest Mappings deeper than
///   [`MAX_YAML_MAPPING_NESTING`] or combine more than [`MAX_YAML_MAPPINGS`].
/// - The errors of the transform's reader.
// C: ReadTransform (:11840).
pub(super) fn read_transform(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    read_transform_inner(r, km)
        .map_err(|e| e.with_context("Error occurred when reading an ASDF 'transform' object."))
}

fn read_transform_inner(r: &mut AsdfReader, km: &KeyMap) -> AstResult<Nested> {
    let reader = tri!(transform_reader(km));
    let mut result = tri!(reader(r, km));
    match tri!(name_and_inverse(r, km, &mut result)) {
        Some(subkm) => {
            let inverse = tri!(read_transform(r, subkm));
            with_inverse(result, inverse)
        }
        None => Ok(result),
    }
}

/// The reader of the transform `km`.
#[inline(never)]
fn transform_reader(km: &KeyMap) -> AstResult<TransformReader> {
    expect_class(km, "transform", |class| {
        format!("Expected KeyMap to hold a transform but got a {class}")
    })?;
    let class = get_asdf_class(km)?;
    let c = class.as_str();
    if is_a_sky_projection(c)? {
        return Ok(|_, km| {
            leaf(simple::read_sky_projection(
                km,
                AngleUnit::Deg,
                AngleUnit::Deg,
            ))
        });
    }
    for (test, reader) in TRANSFORM_READERS {
        if is_a_leaf(test, c)? {
            return Ok(*reader);
        }
    }
    Err(read_error(
        ErrorCode::Byaml,
        &format!("The '{c}' class of ASDF transform is not currently supported by AST."),
    ))
}

/// Give `result`, read from the transform `km`, the transform's `name`, and
/// return the transform's explicit `inverse`, if it has one.
#[inline(never)]
fn name_and_inverse<'k>(
    r: &AsdfReader,
    km: &'k KeyMap,
    result: &mut Nested,
) -> AstResult<Option<&'k KeyMap>> {
    if let Some(name) = get0_c(km, "name", true, None)? {
        if r.preserve_name {
            result.map.set_ident(&name);
        } else {
            result.map.set_id(&name);
        }
    }
    get0_a(km, "inverse", true, Some("transform"))
}

/// The Mapping whose forward transformation is that of `result` and whose
/// inverse is the forward transformation of `inverse`, the explicit inverse
/// of the transform `result` was read from.
///
/// Two PermMaps, neither inverted as read, become one PermMap, whose
/// inverse permutation is the forward permutation of `inverse` and whose
/// constants are those of both; two PolyMaps or two ChebyMaps become one of
/// that class; a `result` equal to `inverse` inverted is kept; any other
/// pair becomes a TranMap.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if `inverse` does not have as many inputs as
///   `result` has outputs and as many outputs as it has inputs.
/// - [`ErrorCode::Yaml`] if the TranMap would nest Mappings deeper than
///   [`MAX_YAML_MAPPING_NESTING`] or combine more than [`MAX_YAML_MAPPINGS`].
// C: the end of ReadTransform (:12003). The Mapping that is built from two
// PermMaps or two polynomials is a new one, without the name set on
// `result`.
#[inline(never)]
fn with_inverse(result: Nested, inverse: Nested) -> AstResult<Nested> {
    let sizes = (result.size, inverse.size);
    let (result, mut inverse) = (result.map, inverse.map);
    if result.nin() != inverse.nout() || result.nout() != inverse.nin() {
        return Err(read_error(
            ErrorCode::Byaml,
            &format!(
                "The number of inputs ({}) and outputs ({}) for the inverse Mapping (a {}) do \
                 not match the numbers required by the parent Mapping (a {}).",
                inverse.nin(),
                inverse.nout(),
                mapping_class_name(inverse.as_ref()),
                mapping_class_name(result.as_ref())
            ),
        ));
    }
    inverse.invert();

    let perms = (
        result.as_any().downcast_ref::<PermMap>(),
        inverse.as_any().downcast_ref::<PermMap>(),
    );
    if let (Some(fwd), Some(inv)) = perms
        && !fwd.is_inverted()
        && inv.is_inverted()
    {
        // The outputs of the forward transformation are those of `result`.
        let outperm = compound::c_perm(fwd, true)?;
        // Each input of the inverse transformation is fed by the output
        // that the forward permutation of `inverse`, as read, gives. It
        // holds one value for each output `inverse` was made with, which
        // are its inputs now it is inverted.
        let nin = inv.nin();
        let mut inperm: Vec<i64> = match inv.stored_outperm() {
            Some(stored) => stored.get(..nin).map(<[i64]>::to_vec).ok_or_else(|| {
                read_error(
                    ErrorCode::Inter,
                    "A PermMap holds fewer permutation values than it has coordinates \
                     (internal AST programming error).",
                )
            })?,
            None => (1..=nin as i64).collect(),
        };
        // The constants of `result`, to which its permutation refers, are
        // followed by those of `inverse`, so the constants the inverse
        // permutation refers to are renumbered.
        let fconst = fwd.constants();
        let nfconst = fconst.len() as i64;
        let mut constants = fconst.to_vec();
        constants.extend_from_slice(inv.constants());
        for value in &mut inperm {
            if *value < 0 {
                *value -= nfconst;
            }
        }
        check_ncoord("PermMap", nin as i64, outperm.len() as i64)?;
        return Nested::leaf(Box::new(PermMap::new(&inperm, &outperm, &constants)?));
    }

    let polys = (
        compound::Poly::of(result.as_ref()),
        compound::Poly::of(inverse.as_ref()),
    );
    if let (Some(fwd), Some(inv)) = polys {
        let nin = result.nin();
        let nout = inverse.nout();
        let coeffs_f = fwd.coeffs(true);
        let coeffs_i = inv.coeffs(false);
        match (fwd, inv) {
            (compound::Poly::Cheby(f), compound::Poly::Cheby(i)) => {
                let (lbnd_f, ubnd_f) = f.domain(true);
                let (lbnd_i, ubnd_i) = i.domain(false);
                return Nested::leaf(Box::new(ChebyMap::new(
                    nin,
                    nout,
                    &coeffs_f,
                    Some(&coeffs_i),
                    &lbnd_f,
                    &ubnd_f,
                    Some(&lbnd_i),
                    Some(&ubnd_i),
                )?));
            }
            (compound::Poly::Plain(_), compound::Poly::Plain(_)) => {
                return Nested::leaf(Box::new(PolyMap::new(
                    nin,
                    nout,
                    &coeffs_f,
                    Some(&coeffs_i),
                )?));
            }
            // A PolyMap and a ChebyMap are kept apart, in a TranMap.
            _ => return tran_map(result, inverse, sizes),
        }
    }

    if result.equal(inverse.as_ref()) {
        return Ok(Nested {
            map: result,
            size: sizes.0,
        });
    }
    tran_map(result, inverse, sizes)
}

/// The TranMap of `map1`, giving its forward transformation, and `map2`,
/// giving its inverse, of sizes `sizes`, failing as C's constructor fails
/// when either lacks the transformation it gives.
fn tran_map(map1: DynMapping, map2: DynMapping, sizes: (Size, Size)) -> AstResult<Nested> {
    let missing = |which: &str, direction: &str| {
        AstError::new(
            ErrorCode::Intrd,
            format!(
                "astInitTranMap(TranMap): The {which} supplied Mapping is not able to \
                 transform coordinates in the {direction} direction."
            ),
        )
    };
    if !map1.has_forward() {
        return Err(missing("first", "forward"));
    }
    if !map2.has_inverse() {
        return Err(missing("second", "inverse"));
    }
    let size = Size::wrap(sizes.0, sizes.1)?;
    Ok(Nested {
        map: Box::new(TranMap::new(map1, map2)?),
        size,
    })
}

/// Check numbers of input and output coordinates of a new Mapping of the
/// class `class`, failing as C's constructors fail for a number that is
/// negative or too large.
pub(super) fn check_ncoord(class: &str, nin: i64, nout: i64) -> AstResult<()> {
    let negative = |code, which: &str, n| {
        AstError::new(
            code,
            format!("astInitMapping({class}): Bad number of {which} coordinates ({n})."),
        )
        .with_context("This number should be zero or more.")
    };
    if nin < 0 {
        return Err(negative(ErrorCode::Badni, "input", nin));
    }
    if nout < 0 {
        // C reports the second line under the input code.
        return Err(negative(ErrorCode::Badni, "output", nout));
    }
    let size = |n: i64| usize::try_from(n).unwrap_or(usize::MAX);
    crate::mappings::check_init_mapping(class, size(nin), size(nout))
}

/// A UnitMap of `n` coordinates, failing as C's constructor fails for a
/// number that is negative or too large.
fn unit_map(n: i32) -> AstResult<UnitMap> {
    check_ncoord("UnitMap", i64::from(n), i64::from(n))?;
    // `check_ncoord` refused a negative `n`.
    UnitMap::new(n as usize)
}

/// The UnitMap the ASDF `identity` transform `km` describes.
///
/// # Errors
///
/// [`ErrorCode::Byaml`] if `km` is not an identity or has no `n_dims`.
// C: ReadIdentity (:9177).
fn read_identity(km: &KeyMap) -> AstResult<DynMapping> {
    read_identity_inner(km)
        .map_err(|e| e.with_context("Error occurred when reading an ASDF 'identity' object."))
}

fn read_identity_inner(km: &KeyMap) -> AstResult<DynMapping> {
    expect_class(km, "identity", |class| {
        format!("Expected KeyMap to hold an identity but got a {class}")
    })?;
    let ndim = get0_i(km, "n_dims", false, 0)?;
    Ok(Box::new(unit_map(ndim)?))
}

#[cfg(test)]
pub(super) mod test_support {
    use super::super::events::EventReader;
    use super::super::tree::{ReadState, read_values};
    use crate::channel::source_sink::StringSource;
    use crate::keymap::KeyMap;

    /// The KeyMap tree of the YAML document `text`, which may use `!s!` for
    /// the STScI tag prefix and `!a!` for the astropy one.
    pub(in crate::channel::yamlchan) fn tree(text: &str) -> KeyMap {
        let text = format!(
            "%YAML 1.1\n%TAG !s! tag:stsci.edu:\n%TAG !a! tag:astropy.org:\n---\n{text}\n...\n"
        );
        let mut source = StringSource::new(&text);
        let mut events = EventReader::new(&mut source, false);
        let mut state = ReadState::new();
        read_values(&mut events, &mut state).expect("the test document reads")
    }

    /// The mapping held as the property `name` of `km`.
    pub(in crate::channel::yamlchan) fn sub<'a>(km: &'a KeyMap, name: &str) -> &'a KeyMap {
        super::class::map_get0a(km, name).unwrap().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{sub, tree};
    use super::*;

    fn reader() -> AsdfReader {
        AsdfReader::new(false)
    }

    #[test]
    fn identity_reads_as_a_unit_map_named_by_its_id() {
        let km = tree("t: !s!asdf/transform/identity-1.2.0 {n_dims: 3, name: ident}");
        let map = read_transform(&mut reader(), sub(&km, "t")).unwrap().map;
        assert_eq!((map.nin(), map.nout()), (3, 3));
        assert_eq!(map.id(), "ident");
        assert_eq!(map.ident(), "");

        let mut r = reader();
        r.preserve_name = true;
        let map = read_transform(&mut r, sub(&km, "t")).unwrap().map;
        assert_eq!(map.ident(), "ident");
    }

    #[test]
    fn a_negative_identity_is_refused_as_a_unit_map_refuses_it() {
        let km = tree("t: !s!asdf/transform/identity-1.2.0 {n_dims: -1}");
        let err = read_transform(&mut reader(), sub(&km, "t")).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Badni);
        assert_eq!(
            err.message(),
            "astInitMapping(UnitMap): Bad number of input coordinates (-1)."
        );
        assert_eq!(
            err.context(),
            [
                "This number should be zero or more.",
                "Error occurred when reading an ASDF 'identity' object.",
                "Error occurred when reading an ASDF 'transform' object.",
            ]
        );
    }

    #[test]
    fn an_identity_without_n_dims_is_refused() {
        let km = tree("t: !s!asdf/transform/identity-1.2.0 {name: x}");
        let err = read_transform(&mut reader(), sub(&km, "t")).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Failed to find property 'n_dims' in a \
             'asdf/transform/identity-1.2.0'."
        );
    }

    #[test]
    fn an_unknown_transform_is_not_supported() {
        let km = tree("t: !s!asdf/transform/tabular-1.2.0 {}");
        let err = read_transform(&mut reader(), sub(&km, "t")).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Expected KeyMap to hold a transform but got a \
             asdf/transform/tabular-1.2.0"
        );
    }

    #[test]
    fn a_document_without_a_wcs_holds_no_object() {
        let km = tree("a: !s!asdf/transform/identity-1.2.0 {n_dims: 1}\nb: [1, 2]");
        let mut native = |_: &KeyMap| -> AstResult<Option<AnyObject>> {
            unreachable!("an ASDF read reads no NATIVE Object")
        };
        let err = yaml_to_ast(&mut reader(), &km, YamlEncoding::Asdf, &mut native).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Notmp);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): No suitable object was found in the supplied YAML text"
        );
    }

    #[test]
    fn report_after_keeps_the_first_message_under_the_second_code() {
        let first = AstError::new(ErrorCode::Mpger, "first").with_context("context");
        let err = report_after(first, ErrorCode::Byaml, "second");
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(err.message(), "first");
        assert_eq!(err.context(), ["context", "second"]);
    }
}
