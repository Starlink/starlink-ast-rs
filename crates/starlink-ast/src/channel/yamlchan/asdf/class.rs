// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The ASDF class of a YAML mapping, the tests of whether it is of a given
//! class and version, and the getters that read a property of a mapping.
//!
//! The class of a mapping is its tag with the STScI or astropy prefix
//! removed, such as `asdf/transform/shift-1.2.0`.
//! Each class test compares the class with a schema and class name, ignoring
//! case, and accepts only the major version it was written for and, for most
//! classes, minor versions up to a given one.
//!
//! A getter reads one property of a mapping, with what to do when it is
//! absent: give a default or report that the property was not found.
//! The errors are those of the C library, which reports a wrong type through
//! the KeyMap that holds the property and a property of the wrong class with
//! its own message.

// C: yamlchan.c `GetAsdfClass` (:4615), `IsA` (:5877), the two `MAKE_TEST`
// macros (:6138 and :6265) and their invocations (:6195-6258 and
// :6328-6340), `IsATransform` (:6355) and the families under
// `IsASkyProjection` (:6379-6436), and the getters `Get0A` (:3881), `Get0C`
// (:3973), `Get0D` (:4050), `Get0I` (:4125), `Get1A` (:4192), `Get1C`
// (:4293), `Get1D` (:4415) and `Get1I` (:4515).
//
// C's getters return a cloned pointer to the KeyMap a property holds
// (`astMapGet0A`); nothing a read does changes those KeyMaps, so the port
// borrows them. C's `ReadSequence` changes one (its SortBy), and the port
// works on a copy there instead (see `values.rs`).

use crate::error::{AstError, AstResult, ErrorCode};
use crate::keymap::{AstType, KeyMap};

use super::super::tree::{ANON_TYPE, ASDF_CLASS_KEY, ASTROPY_TAG, SEQ_TYPE, STSCI_TAG};
use super::{read_error, report_after};

/// What `printf` writes for a null string, as C's messages show a class that
/// could not be found.
pub(super) const NULL_TEXT: &str = "(null)";

/// The ASDF class of the mapping `km`: its tag with the STScI or astropy
/// prefix removed, or an empty string for a mapping with no tag and for a
/// sequence.
///
/// # Errors
///
/// - [`ErrorCode::Inter`] if `km` holds no class, or a blank one.
/// - [`ErrorCode::Basdf`] if the tag has neither prefix.
// C: GetAsdfClass (:4615).
pub(in crate::channel::yamlchan) fn get_asdf_class(km: &KeyMap) -> AstResult<String> {
    let Some(class) = km.get_0c(ASDF_CLASS_KEY)? else {
        return Err(read_error(
            ErrorCode::Inter,
            "No ASDFclass found in KeyMap (internal AST programming error)",
        ));
    };
    if crate::attributes::chr_len(&class) == 0 {
        return Err(read_error(
            ErrorCode::Inter,
            "Blank ASDFclass found in KeyMap (internal AST programming error)",
        ));
    }
    if class == ANON_TYPE || class == SEQ_TYPE {
        Ok(String::new())
    } else if let Some(rest) = class.strip_prefix(STSCI_TAG) {
        Ok(rest.to_string())
    } else if let Some(rest) = class.strip_prefix(ASTROPY_TAG) {
        Ok(rest.to_string())
    } else {
        Err(read_error(
            ErrorCode::Basdf,
            &format!(
                "ASDFclass ({class}) has wrong prefix: should be '{STSCI_TAG}...' or \
                 '{ASTROPY_TAG}...'"
            ),
        ))
    }
}

/// The error with code `code` and the text `text(class)` that C reports
/// naming the class of `km`, the text following the read's prefix.
///
/// If the class cannot be found, the error of finding it comes first, and
/// the text names the class as C prints a null string.
pub(super) fn error_naming_class(
    km: &KeyMap,
    code: ErrorCode,
    text: impl Fn(&str) -> String,
) -> AstError {
    error_naming_class_in(km, code, "astRead(YamlChan)", text)
}

/// [`error_naming_class`] for a message that names the routine `routine` in
/// place of the read's.
pub(super) fn error_naming_class_in(
    km: &KeyMap,
    code: ErrorCode,
    routine: &str,
    text: impl Fn(&str) -> String,
) -> AstError {
    match get_asdf_class(km) {
        Ok(class) => AstError::new(code, format!("{routine}: {}", text(&class))),
        Err(err) => report_after(err, code, &format!("{routine}: {}", text(NULL_TEXT))),
    }
}

/// A class test that failed with an error: the error, and whether the test
/// passed all the same.
///
/// A class whose name matches but whose version is refused passes the test
/// it fails, so a reader that tests a class and reports an error of its own
/// when the test does not pass reports nothing more for it.
/// A class with no version, and a mapping whose class cannot be found, do not
/// pass.
// C: the value of the IsA family of functions after they report an error;
// both MAKE_TEST macros return 1 for a matching class whose version they
// refuse.
#[derive(Debug)]
pub(super) struct ClassError {
    pub(super) err: AstError,
    pub(super) passed: bool,
}

impl ClassError {
    /// `err`, from a test that did not pass.
    fn failed(err: AstError) -> Self {
        ClassError { err, passed: false }
    }

    /// `err`, from a test that passed.
    fn passed(err: AstError) -> Self {
        ClassError { err, passed: true }
    }
}

impl From<ClassError> for AstError {
    fn from(e: ClassError) -> Self {
        e.err
    }
}

/// Whether a class test passes, or the error it fails with.
pub(super) type ClassResult = Result<bool, ClassError>;

/// A class test: the schema and class name, `<schema>/<class>`, and the
/// supported major version and minor version.
#[derive(Debug, Clone, Copy)]
pub(super) struct ClassTest {
    pub(super) name: &'static str,
    pub(super) major: i32,
    pub(super) minor: i32,
}

const fn test(name: &'static str, major: i32, minor: i32) -> ClassTest {
    ClassTest { name, major, minor }
}

// The leaf classes: a minor version above `minor` is refused.
// C: the invocations of the first MAKE_TEST (:6195-6258), in their order.
pub(super) const WCS: ClassTest = test("gwcs/Wcs", 1, 4);
pub(super) const STEP: ClassTest = test("gwcs/Step", 1, 3);
pub(super) const CELESTIAL_FRAME: ClassTest = test("gwcs/Celestial_Frame", 1, 2);
pub(super) const FITSWCS_IMAGING: ClassTest = test("gwcs/Fitswcs_Imaging", 1, 0);
pub(super) const FRAME2D: ClassTest = test("gwcs/Frame2d", 1, 2);
pub(super) const SPHERICAL_CARTESIAN: ClassTest = test("gwcs/Spherical_Cartesian", 1, 3);
pub(super) const IDENTITY: ClassTest = test("asdf/transform/Identity", 1, 4);
pub(super) const SCALE: ClassTest = test("asdf/transform/Scale", 1, 4);
pub(super) const MULTIPLY_SCALE: ClassTest = test("asdf/transform/MultiplyScale", 1, 2);
pub(super) const REMAP_AXES: ClassTest = test("asdf/transform/Remap_Axes", 1, 5);
pub(super) const SHIFT: ClassTest = test("asdf/transform/Shift", 1, 4);
pub(super) const COMPOSE: ClassTest = test("asdf/transform/Compose", 1, 4);
pub(super) const CONCATENATE: ClassTest = test("asdf/transform/Concatenate", 1, 6);
pub(super) const CONSTANT: ClassTest = test("asdf/transform/Constant", 1, 6);
pub(super) const DIVIDE: ClassTest = test("asdf/transform/Divide", 1, 4);
pub(super) const FIX_INPUTS: ClassTest = test("asdf/transform/Fix_Inputs", 1, 4);
pub(super) const AFFINE: ClassTest = test("asdf/transform/Affine", 1, 5);
pub(super) const ROTATE2D: ClassTest = test("asdf/transform/Rotate2d", 1, 5);
pub(super) const ROTATE_SEQUENCE_3D: ClassTest = test("asdf/transform/Rotate_Sequence_3d", 1, 3);
pub(super) const ROTATE3D: ClassTest = test("asdf/transform/Rotate3d", 1, 5);
pub(super) const LINEAR1D: ClassTest = test("asdf/transform/Linear1d", 1, 2);
pub(super) const ORTHO_POLYNOMIAL: ClassTest = test("asdf/transform/Ortho_Polynomial", 1, 2);
pub(super) const PLANAR2D: ClassTest = test("asdf/transform/Planar2d", 1, 2);
pub(super) const POLYNOMIAL: ClassTest = test("asdf/transform/Polynomial", 1, 3);
pub(super) const CONIC_EQUAL_AREA: ClassTest = test("asdf/transform/Conic_Equal_Area", 1, 5);
pub(super) const CONIC_EQUIDISTANT: ClassTest = test("asdf/transform/Conic_Equidistant", 1, 5);
pub(super) const CONIC_ORTHOMORPHIC: ClassTest = test("asdf/transform/Conic_Orthomorphic", 1, 5);
pub(super) const CONIC_PERSPECTIVE: ClassTest = test("asdf/transform/Conic_Perspective", 1, 5);
pub(super) const CYLINDRICAL_EQUAL_AREA: ClassTest =
    test("asdf/transform/Cylindrical_Equal_Area", 1, 5);
pub(super) const CYLINDRICAL_PERSPECTIVE: ClassTest =
    test("asdf/transform/Cylindrical_Perspective", 1, 5);
pub(super) const MERCATOR: ClassTest = test("asdf/transform/Mercator", 1, 4);
pub(super) const PLATE_CARREE: ClassTest = test("asdf/transform/Plate_Carree", 1, 4);
pub(super) const HEALPIX: ClassTest = test("asdf/transform/Healpix", 1, 4);
pub(super) const HEALPIX_POLAR: ClassTest = test("asdf/transform/Healpix_Polar", 1, 4);
pub(super) const BONNE_EQUAL_AREA: ClassTest = test("asdf/transform/Bonne_Equal_Area", 1, 5);
pub(super) const POLYCONIC: ClassTest = test("asdf/transform/PolyConic", 1, 4);
pub(super) const HAMMER_AITOFF: ClassTest = test("asdf/transform/Hammer_Aitoff", 1, 4);
pub(super) const MOLLEWEIDE: ClassTest = test("asdf/transform/Molleweide", 1, 4);
pub(super) const PARABOLIC: ClassTest = test("asdf/transform/Parabolic", 1, 4);
pub(super) const SANSON_FLAMSTEED: ClassTest = test("asdf/transform/Sanson_Flamsteed", 1, 4);
pub(super) const COBE_QUAD_SPHERICAL_CUBE: ClassTest =
    test("asdf/transform/Cobe_Quad_Spherical_Cube", 1, 4);
pub(super) const QUAD_SPHERICAL_CUBE: ClassTest = test("asdf/transform/Quad_Spherical_Cube", 1, 4);
pub(super) const TANGENTIAL_SPHERICAL_CUBE: ClassTest =
    test("asdf/transform/Tangential_Spherical_Cube", 1, 4);
pub(super) const AIRY: ClassTest = test("asdf/transform/Airy", 1, 4);
pub(super) const GNOMONIC: ClassTest = test("asdf/transform/Gnomonic", 1, 4);
pub(super) const SLANT_ORTHOGRAPHIC: ClassTest = test("asdf/transform/Slant_Orthographic", 1, 4);
pub(super) const SLANT_ZENITHAL_PERSPECTIVE: ClassTest =
    test("asdf/transform/Slant_Zenithal_Perspective", 1, 4);
pub(super) const STEREOGRAPHIC: ClassTest = test("asdf/transform/Stereographic", 1, 4);
pub(super) const ZENITHAL_EQUAL_AREA: ClassTest = test("asdf/transform/Zenithal_Equal_Area", 1, 4);
pub(super) const ZENITHAL_EQUIDISTANT: ClassTest =
    test("asdf/transform/Zenithal_Equidistant", 1, 4);
pub(super) const ZENITHAL_PERSPECTIVE: ClassTest =
    test("asdf/transform/Zenithal_Perspective", 1, 5);
pub(super) const FK4: ClassTest = test("astropy/coordinates/frames/Fk4", 1, 2);
pub(super) const FK4_NOETERMS: ClassTest = test("astropy/coordinates/frames/Fk4Noeterms", 1, 2);
pub(super) const FK5: ClassTest = test("astropy/coordinates/frames/Fk5", 1, 2);
pub(super) const ECLIPTIC: ClassTest = test("astropy/coordinates/frames/Ecliptic", 1, 0);
pub(super) const BARYCENTRICMEANECLIPTIC: ClassTest =
    test("astropy/coordinates/frames/Barycentricmeanecliptic", 1, 0);
pub(super) const ALTAZ: ClassTest = test("astropy/coordinates/frames/Altaz", 1, 0);
pub(super) const GALACTIC: ClassTest = test("astropy/coordinates/frames/Galactic", 1, 2);
pub(super) const SUPERGALACTIC: ClassTest = test("astropy/coordinates/frames/SuperGalactic", 1, 0);
pub(super) const ICRS: ClassTest = test("astropy/coordinates/frames/Icrs", 1, 3);
pub(super) const TIME: ClassTest = test("asdf/time/Time", 1, 4);
pub(super) const EARTH_LOCATION: ClassTest = test("astropy/coordinates/EarthLocation", 1, 2);
pub(super) const QUANTITY: ClassTest = test("asdf/unit/Quantity", 1, 3);
pub(super) const NDARRAY: ClassTest = test("asdf/core/NDArray", 1, 1);

// The classes with subclasses: a minor version below `minor` is refused.
// C: the invocations of the second MAKE_TEST (:6328-6340).
pub(super) const FRAME: ClassTest = test("gwcs/Frame", 1, 0);
pub(super) const BASEFRAME: ClassTest = test("astropy/coordinates/frames/Baseframe", 1, 0);

/// Every leaf class test, in C's order.
#[cfg(test)]
pub(super) const LEAF_TESTS: &[ClassTest] = &[
    WCS,
    STEP,
    CELESTIAL_FRAME,
    FITSWCS_IMAGING,
    FRAME2D,
    SPHERICAL_CARTESIAN,
    IDENTITY,
    SCALE,
    MULTIPLY_SCALE,
    REMAP_AXES,
    SHIFT,
    COMPOSE,
    CONCATENATE,
    CONSTANT,
    DIVIDE,
    FIX_INPUTS,
    AFFINE,
    ROTATE2D,
    ROTATE_SEQUENCE_3D,
    ROTATE3D,
    LINEAR1D,
    ORTHO_POLYNOMIAL,
    PLANAR2D,
    POLYNOMIAL,
    CONIC_EQUAL_AREA,
    CONIC_EQUIDISTANT,
    CONIC_ORTHOMORPHIC,
    CONIC_PERSPECTIVE,
    CYLINDRICAL_EQUAL_AREA,
    CYLINDRICAL_PERSPECTIVE,
    MERCATOR,
    PLATE_CARREE,
    HEALPIX,
    HEALPIX_POLAR,
    BONNE_EQUAL_AREA,
    POLYCONIC,
    HAMMER_AITOFF,
    MOLLEWEIDE,
    PARABOLIC,
    SANSON_FLAMSTEED,
    COBE_QUAD_SPHERICAL_CUBE,
    QUAD_SPHERICAL_CUBE,
    TANGENTIAL_SPHERICAL_CUBE,
    AIRY,
    GNOMONIC,
    SLANT_ORTHOGRAPHIC,
    SLANT_ZENITHAL_PERSPECTIVE,
    STEREOGRAPHIC,
    ZENITHAL_EQUAL_AREA,
    ZENITHAL_EQUIDISTANT,
    ZENITHAL_PERSPECTIVE,
    FK4,
    FK4_NOETERMS,
    FK5,
    ECLIPTIC,
    BARYCENTRICMEANECLIPTIC,
    ALTAZ,
    GALACTIC,
    SUPERGALACTIC,
    ICRS,
    TIME,
    EARTH_LOCATION,
    QUANTITY,
    NDARRAY,
];

/// C's `%d` conversion at the start of `text`: white space skipped, an
/// optional sign and at least one digit; the value and the number of bytes
/// read, or `None` if there is no number.
// A value beyond the range of `i32` is clamped to that of `i64` and then
// truncated, as the C libraries of macOS and glibc convert with `strtoimax`
// or `strtol` and then cast to `int`.
pub(super) fn scan_int(text: &[u8]) -> Option<(i32, usize)> {
    let mut i = 0;
    while i < text.len() && crate::attributes::is_space(text[i]) {
        i += 1;
    }
    let negative = match text.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let start = i;
    let mut value: i64 = 0;
    let mut overflow = false;
    while let Some(d) = text.get(i).filter(|b| b.is_ascii_digit()) {
        let digit = i64::from(d - b'0');
        match value.checked_mul(10).and_then(|v| v.checked_add(digit)) {
            Some(v) => value = v,
            None => overflow = true,
        }
        i += 1;
    }
    if i == start {
        return None;
    }
    let value = match (overflow, negative) {
        (true, false) => i64::MAX,
        (true, true) => i64::MIN,
        (false, false) => value,
        (false, true) => -value,
    };
    Some((value as i32, i))
}

/// The three numbers of C's `sscanf( text, "-%d.%d.%d", ... )`, or `None`
/// if fewer than three are read.
fn scan_version(text: &[u8]) -> Option<(i32, i32, i32)> {
    let mut pos = 0;
    let mut numbers = [0; 3];
    for (i, number) in numbers.iter_mut().enumerate() {
        let literal = if i == 0 { b'-' } else { b'.' };
        if text.get(pos) != Some(&literal) {
            return None;
        }
        pos += 1;
        let (value, used) = scan_int(&text[pos..])?;
        *number = value;
        pos += used;
    }
    Some((numbers[0], numbers[1], numbers[2]))
}

/// Whether the first `n` bytes of `class` equal those of `name`, ignoring
/// ASCII case, as C's `strncasecmp( class, name, n ) == 0` decides: a
/// `name` shorter than `n` differs.
pub(super) fn starts_like(class: &[u8], name: &[u8], n: usize) -> bool {
    (0..n).all(|i| {
        let a = class.get(i).map_or(0, u8::to_ascii_lowercase);
        let b = name.get(i).map_or(0, u8::to_ascii_lowercase);
        a == b
    })
}

/// Which minor versions a class test refuses.
#[derive(Clone, Copy)]
enum MinorRule {
    /// A minor version above the test's (the leaf classes).
    Above,
    /// A minor version below the test's (the classes with subclasses).
    Below,
}

// C: the test both `MAKE_TEST` macros make once they find no subclass.
/// The test of `class` against `t` once no subclass matches: whether the
/// name before the version matches, and if it does, whether the version is
/// one the reader supports.
///
/// The name before the first `-` matches if it is the whole of the test's
/// name, ignoring ASCII case.
///
/// # Errors
///
/// [`ErrorCode::Basdf`] for a class with no version, for a matching class
/// whose version is not three numbers, and for a matching class with an
/// unsupported major or minor version.
/// A minor version refused for being above the supported one is reported as
/// "should be at least", as C words it.
fn version_test(t: &ClassTest, class: &str, rule: MinorRule) -> ClassResult {
    let Some(p) = class.find('-') else {
        return Err(ClassError::failed(read_error(
            ErrorCode::Basdf,
            &format!("ASDF class ({class}) has no version number."),
        )));
    };
    if p != t.name.len() || !starts_like(class.as_bytes(), t.name.as_bytes(), p) {
        return Ok(false);
    }
    let Some((major, minor, _patch)) = scan_version(&class.as_bytes()[p..]) else {
        return Err(ClassError::passed(read_error(
            ErrorCode::Basdf,
            &format!("ASDF class ({class}) has unexpected version number format."),
        )));
    };
    if major != t.major {
        return Err(ClassError::passed(read_error(
            ErrorCode::Basdf,
            &format!(
                "ASDF class ({class}) unsupported major version number {major} (should be {}).",
                t.major
            ),
        )));
    }
    let refused = match rule {
        MinorRule::Above => minor > t.minor,
        MinorRule::Below => minor < t.minor,
    };
    if refused {
        return Err(ClassError::passed(read_error(
            ErrorCode::Basdf,
            &format!(
                "ASDF class ({class}) unsupported minor version number {minor} (should be at \
                 least {}).",
                t.minor
            ),
        )));
    }
    Ok(true)
}

/// Whether `class` is the leaf class `t`, at a version the reader supports.
///
/// # Errors
///
/// As for the version check: see [`is_a`].
// C: the first MAKE_TEST (:6138).
pub(super) fn is_a_leaf(t: &ClassTest, class: &str) -> ClassResult {
    version_test(t, class, MinorRule::Above)
}

/// Whether `class` is a Frame: a celestial frame, a 2-D frame, or `frame`
/// itself.
// C: IsAFrame, the second MAKE_TEST (:6265) with its subtests.
pub(super) fn is_a_frame(class: &str) -> ClassResult {
    with_subclasses(&FRAME, &[&CELESTIAL_FRAME, &FRAME2D], class)
}

/// Whether `class` is a reference frame of the classes the reader knows, or
/// `baseframe` itself.
// C: IsABaseframe, the second MAKE_TEST with its subtests.
pub(super) fn is_a_baseframe(class: &str) -> ClassResult {
    with_subclasses(
        &BASEFRAME,
        &[
            &FK4,
            &FK4_NOETERMS,
            &FK5,
            &BARYCENTRICMEANECLIPTIC,
            &ECLIPTIC,
            &ALTAZ,
            &GALACTIC,
            &SUPERGALACTIC,
            &ICRS,
        ],
        class,
    )
}

/// Whether `class` is one of the leaf classes `subclasses` or, failing that,
/// the class `t` that has them.
///
/// A class with no version fails the first subclass test, and then the test
/// of `t` itself, which reports the same error again: the error holds its
/// message twice.
// C: the second MAKE_TEST (:6265), whose test of the class itself does not
// check the status the subclass tests leave.
fn with_subclasses(t: &ClassTest, subclasses: &[&ClassTest], class: &str) -> ClassResult {
    match any_leaf(subclasses, class) {
        Ok(true) => Ok(true),
        Ok(false) => version_test(t, class, MinorRule::Below),
        Err(e) if e.passed => Err(e),
        Err(e) => match version_test(t, class, MinorRule::Below) {
            Err(again) => {
                let text = again.err.message().to_string();
                Err(ClassError::failed(e.err.with_context(text)))
            }
            // A subclass test fails without passing only for a class with no
            // version, which this test refuses too.
            Ok(_) => Err(e),
        },
    }
}

/// Whether any of `tests` passes for `class`, trying them in order.
fn any_leaf(tests: &[&ClassTest], class: &str) -> ClassResult {
    for t in tests {
        if is_a_leaf(t, class)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `class` is a transform the reader reads.
// C: IsATransform (:6355).
pub(super) fn is_a_transform(class: &str) -> ClassResult {
    Ok(any_leaf(
        &[
            &IDENTITY,
            &SCALE,
            &MULTIPLY_SCALE,
            &REMAP_AXES,
            &SHIFT,
            &COMPOSE,
            &CONCATENATE,
            &CONSTANT,
            &DIVIDE,
            &FIX_INPUTS,
            &AFFINE,
            &ROTATE2D,
            &ROTATE_SEQUENCE_3D,
            &ROTATE3D,
            &LINEAR1D,
            &ORTHO_POLYNOMIAL,
            &PLANAR2D,
            &POLYNOMIAL,
        ],
        class,
    )? || is_a_sky_projection(class)?
        || any_leaf(&[&SPHERICAL_CARTESIAN, &FITSWCS_IMAGING], class)?)
}

/// Whether `class` is a sky projection of one of the families the reader
/// knows.
// C: IsASkyProjection (:6379).
pub(super) fn is_a_sky_projection(class: &str) -> ClassResult {
    Ok(is_a_conic(class)?
        || is_a_cylindrical(class)?
        || any_leaf(&[&HEALPIX, &HEALPIX_POLAR], class)?
        || is_a_pseudo_conic(class)?
        || is_a_pseudo_cylindrical(class)?
        || is_a_quad_cube(class)?
        || is_a_zenithal(class)?)
}

// C: IsAConic.
fn is_a_conic(class: &str) -> ClassResult {
    any_leaf(
        &[
            &CONIC_EQUAL_AREA,
            &CONIC_EQUIDISTANT,
            &CONIC_ORTHOMORPHIC,
            &CONIC_PERSPECTIVE,
        ],
        class,
    )
}

// C: IsACylindrical.
fn is_a_cylindrical(class: &str) -> ClassResult {
    any_leaf(
        &[
            &CYLINDRICAL_EQUAL_AREA,
            &CYLINDRICAL_PERSPECTIVE,
            &MERCATOR,
            &PLATE_CARREE,
        ],
        class,
    )
}

// C: IsAPseudoConic.
fn is_a_pseudo_conic(class: &str) -> ClassResult {
    any_leaf(&[&BONNE_EQUAL_AREA, &POLYCONIC], class)
}

// C: IsAPseudoCylindrical.
fn is_a_pseudo_cylindrical(class: &str) -> ClassResult {
    any_leaf(
        &[&HAMMER_AITOFF, &MOLLEWEIDE, &PARABOLIC, &SANSON_FLAMSTEED],
        class,
    )
}

// C: IsAQuadCube.
fn is_a_quad_cube(class: &str) -> ClassResult {
    any_leaf(
        &[
            &COBE_QUAD_SPHERICAL_CUBE,
            &QUAD_SPHERICAL_CUBE,
            &TANGENTIAL_SPHERICAL_CUBE,
        ],
        class,
    )
}

// C: IsAZenithal.
fn is_a_zenithal(class: &str) -> ClassResult {
    any_leaf(
        &[
            &AIRY,
            &GNOMONIC,
            &SLANT_ORTHOGRAPHIC,
            &SLANT_ZENITHAL_PERSPECTIVE,
            &STEREOGRAPHIC,
            &ZENITHAL_EQUAL_AREA,
            &ZENITHAL_EQUIDISTANT,
            &ZENITHAL_PERSPECTIVE,
        ],
        class,
    )
}

/// Whether the mapping `km` is of the ASDF class `class` (such as `wcs`,
/// `transform` or `fk5`), or of one of its subclasses, at a version the
/// reader supports.
///
/// The classes are grouped by schema; a class name that is not one of the
/// schema of `km`'s class gives false.
///
/// # Errors
///
/// The errors of [`get_asdf_class`], and [`ErrorCode::Basdf`] for a class
/// that matches but has no version, a version that is not three numbers, or
/// an unsupported major or minor version.
// C: IsA (:5877).
pub(super) fn is_a(km: &KeyMap, class: &str) -> ClassResult {
    let km_class = get_asdf_class(km).map_err(ClassError::failed)?;
    let c = km_class.as_str();
    if c.starts_with("gwcs/") {
        match class {
            "wcs" => is_a_leaf(&WCS, c),
            "step" => is_a_leaf(&STEP, c),
            "celestial_frame" => is_a_leaf(&CELESTIAL_FRAME, c),
            "frame" => is_a_frame(c),
            "frame2d" => is_a_leaf(&FRAME2D, c),
            "spherical_cartesian" => is_a_leaf(&SPHERICAL_CARTESIAN, c),
            "fitswcs_imaging" => is_a_leaf(&FITSWCS_IMAGING, c),
            // The gwcs schema defines some transforms of its own.
            "transform" => {
                Ok(is_a_leaf(&SPHERICAL_CARTESIAN, c)? || is_a_leaf(&FITSWCS_IMAGING, c)?)
            }
            _ => Ok(false),
        }
    } else if c.starts_with("asdf/transform/") {
        let leaf = |t: &ClassTest| is_a_leaf(t, c);
        match class {
            "transform" => is_a_transform(c),
            "skyprojection" => is_a_sky_projection(c),
            "identity" => leaf(&IDENTITY),
            "scale" => leaf(&SCALE),
            "multiplyscale" => leaf(&MULTIPLY_SCALE),
            "remap_axes" => leaf(&REMAP_AXES),
            "shift" => leaf(&SHIFT),
            "compose" => leaf(&COMPOSE),
            "concatenate" => leaf(&CONCATENATE),
            "constant" => leaf(&CONSTANT),
            "divide" => leaf(&DIVIDE),
            "fix_inputs" => leaf(&FIX_INPUTS),
            "affine" => leaf(&AFFINE),
            "rotate2d" => leaf(&ROTATE2D),
            "rotate_sequence_3d" => leaf(&ROTATE_SEQUENCE_3D),
            "rotate3d" => leaf(&ROTATE3D),
            "linear1d" => leaf(&LINEAR1D),
            "ortho_polynomial" => leaf(&ORTHO_POLYNOMIAL),
            "planar2d" => leaf(&PLANAR2D),
            "polynomial" => leaf(&POLYNOMIAL),
            "conic" => is_a_conic(c),
            "conic_equal_area" => leaf(&CONIC_EQUAL_AREA),
            "conic_equidistant" => leaf(&CONIC_EQUIDISTANT),
            "conic_orthomorphic" => leaf(&CONIC_ORTHOMORPHIC),
            "conic_perspective" => leaf(&CONIC_PERSPECTIVE),
            "cylindrical" => is_a_cylindrical(c),
            "cylindrical_equal_area" => leaf(&CYLINDRICAL_EQUAL_AREA),
            "cylindrical_perspective" => leaf(&CYLINDRICAL_PERSPECTIVE),
            "mercator" => leaf(&MERCATOR),
            "plate_carree" => leaf(&PLATE_CARREE),
            "healpix" => leaf(&HEALPIX),
            "healpix_polar" => leaf(&HEALPIX_POLAR),
            "pseudoconic" => is_a_pseudo_conic(c),
            "bonne_equal_area" => leaf(&BONNE_EQUAL_AREA),
            "polyconic" => leaf(&POLYCONIC),
            "pseudocylindrical" => is_a_pseudo_cylindrical(c),
            "hammer_aitoff" => leaf(&HAMMER_AITOFF),
            "molleweide" => leaf(&MOLLEWEIDE),
            "parabolic" => leaf(&PARABOLIC),
            "sanson_flamsteed" => leaf(&SANSON_FLAMSTEED),
            "quadcube" => is_a_quad_cube(c),
            "cobe_quad_spherical_cube" => leaf(&COBE_QUAD_SPHERICAL_CUBE),
            "quad_spherical_cube" => leaf(&QUAD_SPHERICAL_CUBE),
            "tangential_spherical_cube" => leaf(&TANGENTIAL_SPHERICAL_CUBE),
            "zenithal" => is_a_zenithal(c),
            "airy" => leaf(&AIRY),
            "gnomonic" => leaf(&GNOMONIC),
            "slant_orthographic" => leaf(&SLANT_ORTHOGRAPHIC),
            "slant_zenithal_perspective" => leaf(&SLANT_ZENITHAL_PERSPECTIVE),
            "stereographic" => leaf(&STEREOGRAPHIC),
            "zenithal_equal_area" => leaf(&ZENITHAL_EQUAL_AREA),
            "zenithal_equidistant" => leaf(&ZENITHAL_EQUIDISTANT),
            "zenithal_perspective" => leaf(&ZENITHAL_PERSPECTIVE),
            _ => Ok(false),
        }
    } else if c.starts_with("asdf/time/") {
        match class {
            "time" => is_a_leaf(&TIME, c),
            _ => Ok(false),
        }
    } else if c.starts_with("asdf/unit/") {
        match class {
            "quantity" => is_a_leaf(&QUANTITY, c),
            _ => Ok(false),
        }
    } else if c.starts_with("asdf/core/") {
        match class {
            "ndarray" => is_a_leaf(&NDARRAY, c),
            _ => Ok(false),
        }
    } else if c.starts_with("astropy/coordinates/earthlocation-") {
        match class {
            "earthlocation" => is_a_leaf(&EARTH_LOCATION, c),
            _ => Ok(false),
        }
    } else if c.starts_with("astropy/coordinates/frames/") {
        match class {
            "baseframe" => is_a_baseframe(c),
            "fk4" => is_a_leaf(&FK4, c),
            "fk4noeterms" => is_a_leaf(&FK4_NOETERMS, c),
            "fk5" => is_a_leaf(&FK5, c),
            "barycentricmeanecliptic" => {
                Ok(is_a_leaf(&BARYCENTRICMEANECLIPTIC, c)? || is_a_leaf(&ECLIPTIC, c)?)
            }
            "altaz" => is_a_leaf(&ALTAZ, c),
            "galactic" => is_a_leaf(&GALACTIC, c),
            "supergalactic" => is_a_leaf(&SUPERGALACTIC, c),
            "icrs" => is_a_leaf(&ICRS, c),
            _ => Ok(false),
        }
    } else {
        Ok(false)
    }
}

// C: read as `astMapGet0A` reads it.
/// The KeyMap `key` holds in `km`: `None` if `km` has no such key, and the
/// KeyMap's error if the value is not an Object.
pub(super) fn map_get0a<'a>(km: &'a KeyMap, key: &str) -> AstResult<Option<&'a KeyMap>> {
    if km.map_type(key)? == AstType::Object {
        match km
            .entry_view(key)
            .and_then(|(_, maps)| maps.into_iter().next())
        {
            Some(sub) => Ok(Some(sub)),
            None => Err(not_a_key_map(key)),
        }
    } else {
        match km.get_0a(key)? {
            None => Ok(None),
            Some(_) => Err(not_a_key_map(key)),
        }
    }
}

/// The error for an Object entry of the YAML tree that is not a KeyMap,
/// which the tree never holds.
// Port-only: C would pass the Object on and fail later.
fn not_a_key_map(key: &str) -> AstError {
    read_error(
        ErrorCode::Inter,
        &format!("The value of '{key}' is not a KeyMap (internal AST programming error)."),
    )
}

/// The error C's getters report for a property `name` that `km` lacks.
fn not_found(km: &KeyMap, name: &str) -> AstError {
    error_naming_class(km, ErrorCode::Byaml, |class| {
        format!("Failed to find property '{name}' in a '{class}'.")
    })
}

/// The text of that error when it follows another error, after which C
/// finds no class.
fn not_found_text(name: &str) -> String {
    format!("astRead(YamlChan): Failed to find property '{name}' in a '{NULL_TEXT}'.")
}

/// The mapping held as the property `name` of `km`, which must be of the
/// ASDF class `class` if one is given.
///
/// `None` if `km` has no such property and `usedef` is true.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if the property is absent and `usedef` is false,
///   or is of the wrong class.
/// - The KeyMap's error if the property is not a mapping.
/// - The errors of [`is_a`].
// C: Get0A (:3881), whose default is always NULL where the read calls it.
pub(super) fn get0_a<'a>(
    km: &'a KeyMap,
    name: &str,
    usedef: bool,
    class: Option<&str>,
) -> AstResult<Option<&'a KeyMap>> {
    let Some(result) = map_get0a(km, name)? else {
        return if usedef {
            Ok(None)
        } else {
            Err(not_found(km, name))
        };
    };
    if let Some(class) = class
        && !is_a(result, class)?
    {
        let ina = get_asdf_class(km);
        let found = get_asdf_class(result);
        let err = match (ina, found) {
            (Ok(ina), Ok(found)) if crate::attributes::chr_len(&ina) > 0 => read_error(
                ErrorCode::Byaml,
                &format!(
                    "Property '{name}' in a '{ina}' has class '{found}' which is not of the \
                     required class '{class}'."
                ),
            ),
            (Ok(_), Ok(found)) => read_error(
                ErrorCode::Byaml,
                &format!(
                    "Property '{name}' has class '{found}' which is not of the required class \
                     '{class}'."
                ),
            ),
            // The class of the property cannot be found: it prints as a null
            // string.
            (Ok(ina), Err(err)) if crate::attributes::chr_len(&ina) > 0 => report_after(
                err,
                ErrorCode::Byaml,
                &format!(
                    "astRead(YamlChan): Property '{name}' in a '{ina}' has class '{NULL_TEXT}' \
                     which is not of the required class '{class}'."
                ),
            ),
            // With the class of `km` unknown, or blank, C uses the shorter
            // text, and after an error the property's class prints as a null
            // string too.
            (Err(err), _) | (_, Err(err)) => report_after(
                err,
                ErrorCode::Byaml,
                &format!(
                    "astRead(YamlChan): Property '{name}' has class '{NULL_TEXT}' which is not \
                     of the required class '{class}'."
                ),
            ),
        };
        return Err(err);
    }
    Ok(Some(result))
}

/// The string held as the property `name` of `km`, or `def` if it is absent
/// and `usedef` is true.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if the property is absent and `usedef` is false.
/// - The KeyMap's error if the value cannot be read as a string; when
///   `usedef` is false it is followed by the not-found error, whose code the
///   error takes.
// C: Get0C (:3973). Its error for an absent property is not conditional on
// the status, so it follows the KeyMap's.
pub(super) fn get0_c(
    km: &KeyMap,
    name: &str,
    usedef: bool,
    def: Option<&str>,
) -> AstResult<Option<String>> {
    match km.get_0c(name) {
        Ok(Some(value)) => Ok(Some(value)),
        Ok(None) if usedef => Ok(def.map(str::to_string)),
        Ok(None) => Err(not_found(km, name)),
        Err(err) if usedef => Err(err),
        Err(err) => Err(report_after(err, ErrorCode::Byaml, &not_found_text(name))),
    }
}

/// The number held as the property `name` of `km`, or `def` if it is absent
/// and `usedef` is true.
///
/// A property that is a mapping is read as a quantity, its unit ignored.
///
/// # Errors
///
/// As for [`get0_c`], and those of
/// [`get_quantity`](super::values::get_quantity).
// C: Get0D (:4050).
pub(super) fn get0_d(km: &KeyMap, name: &str, usedef: bool, def: f64) -> AstResult<f64> {
    if km.map_type(name)? == AstType::Object {
        return super::values::get_quantity(km, name, None, usedef, def);
    }
    match km.get_0d(name) {
        Ok(Some(value)) => Ok(value),
        Ok(None) if usedef => Ok(def),
        Ok(None) => Err(not_found(km, name)),
        Err(err) if usedef => Err(err),
        Err(err) => Err(report_after(err, ErrorCode::Byaml, &not_found_text(name))),
    }
}

/// The integer held as the property `name` of `km`, or `def` if it is
/// absent and `usedef` is true.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if the property is absent and `usedef` is false.
/// - The KeyMap's error if the value cannot be read as an integer.
// C: Get0I (:4125).
pub(super) fn get0_i(km: &KeyMap, name: &str, usedef: bool, def: i32) -> AstResult<i32> {
    match km.get_0i(name)? {
        Some(value) => Ok(value),
        None if usedef => Ok(def),
        None => Err(not_found(km, name)),
    }
}

/// C's `mxval`: the most values to read, and whether exactly that many must
/// be found, which C says with a negative `mxval`.
fn max_values(mxval: i32) -> (usize, bool) {
    (mxval.unsigned_abs() as usize, mxval < 0)
}

/// The error for a property `name` of `km` with the wrong number of values.
///
/// C passes the expected number where the message says "is" and the number
/// found where it says "should be", and so does this.
fn wrong_length(km: &KeyMap, name: &str, mxval: usize, nval: usize) -> AstError {
    error_naming_class(km, ErrorCode::Byaml, |class| {
        format!("Property '{name}' in a '{class}' has wrong length (is {mxval}, should be {nval}).")
    })
}

/// The values read by a `get1_*` getter, checked as C checks them.
fn checked<T>(
    km: &KeyMap,
    name: &str,
    usedef: bool,
    mxval: i32,
    values: Option<Vec<T>>,
) -> AstResult<Option<Vec<T>>> {
    let (mxval, report) = max_values(mxval);
    match values {
        None if usedef => Ok(None),
        None => Err(not_found(km, name)),
        Some(values) if report && values.len() != mxval => {
            Err(wrong_length(km, name, mxval, values.len()))
        }
        Some(values) => Ok(Some(values)),
    }
}

/// The mappings held as the property `name` of `km`, at most `|mxval|` of
/// them, and exactly that many if `mxval` is negative.
///
/// `None` if the property is absent and `usedef` is true.
///
/// # Errors
///
/// - [`ErrorCode::Byaml`] if the property is absent and `usedef` is false,
///   or has the wrong number of values.
/// - The KeyMap's error if a value is not a mapping.
// C: Get1A (:4192).
pub(super) fn get1_a<'a>(
    km: &'a KeyMap,
    name: &str,
    usedef: bool,
    mxval: i32,
) -> AstResult<Option<Vec<&'a KeyMap>>> {
    let (max, _) = max_values(mxval);
    let values = if km.map_type(name)? == AstType::Object {
        km.entry_view(name).map(|(n, maps)| {
            if maps.len() != n {
                Err(not_a_key_map(name))
            } else {
                Ok(maps.into_iter().take(max).collect())
            }
        })
    } else {
        // Any other type fails to convert at its first value, or is absent.
        km.get_1a(name)?.map(|_| Err(not_a_key_map(name)))
    };
    let values = values.transpose()?;
    checked(km, name, usedef, mxval, values)
}

/// The strings held as the property `name` of `km`, as [`get1_a`] reads
/// mappings.
///
/// A property all of whose values are empty strings counts as absent, as
/// does one that holds mappings.
///
/// # Errors
///
/// As for [`get1_a`], with the KeyMap's error for a value that cannot be
/// read as a string.
// C: Get1C (:4293), which takes a property of no characters to be absent
// (`astMapLenC` is zero).
pub(super) fn get1_c(
    km: &KeyMap,
    name: &str,
    usedef: bool,
    mxval: i32,
) -> AstResult<Option<Vec<String>>> {
    let (max, _) = max_values(mxval);
    let values = if km.map_len_c(name)? == 0 {
        None
    } else {
        km.get_1c_max(name, max)?
    };
    checked(km, name, usedef, mxval, values)
}

/// The numbers held as the property `name` of `km`, as [`get1_a`] reads
/// mappings.
///
/// # Errors
///
/// As for [`get1_a`], with the KeyMap's error for a value that cannot be
/// read as a number.
// C: Get1D (:4415).
pub(super) fn get1_d(
    km: &KeyMap,
    name: &str,
    usedef: bool,
    mxval: i32,
) -> AstResult<Option<Vec<f64>>> {
    let (max, _) = max_values(mxval);
    let values = km.get_1d_max(name, max)?;
    checked(km, name, usedef, mxval, values)
}

/// The integers held as the property `name` of `km`, as [`get1_a`] reads
/// mappings.
///
/// # Errors
///
/// As for [`get1_a`], with the KeyMap's error for a value that cannot be
/// read as an integer.
// C: Get1I (:4515).
pub(super) fn get1_i(
    km: &KeyMap,
    name: &str,
    usedef: bool,
    mxval: i32,
) -> AstResult<Option<Vec<i32>>> {
    let (max, _) = max_values(mxval);
    let values = km.get_1i_max(name, max)?;
    checked(km, name, usedef, mxval, values)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{sub, tree};
    use super::*;

    /// The error of `is_a` for the class `class` tested as `test`.
    fn is_a_error(class: &str, test: &str) -> AstError {
        let km = tree(&format!("x: !<tag:stsci.edu:{class}> {{a: 1}}"));
        is_a(sub(&km, "x"), test).unwrap_err().err
    }

    #[test]
    fn every_leaf_test_accepts_its_own_versions() {
        for t in LEAF_TESTS {
            let name = t.name.to_ascii_lowercase();
            for minor in 0..=t.minor {
                let class = format!("{name}-{}.{minor}.0", t.major);
                assert!(is_a_leaf(t, &class).unwrap(), "{class}");
            }
            let above = format!("{name}-{}.{}.0", t.major, t.minor + 1);
            assert_eq!(
                is_a_leaf(t, &above).unwrap_err().err.message(),
                format!(
                    "astRead(YamlChan): ASDF class ({above}) unsupported minor version number \
                     {} (should be at least {}).",
                    t.minor + 1,
                    t.minor
                )
            );
        }
    }

    #[test]
    fn version_errors_have_c_messages() {
        let cases = [
            (
                "gwcs/wcs-2.0.0",
                "ASDF class (gwcs/wcs-2.0.0) unsupported major version number 2 (should be 1).",
            ),
            (
                "gwcs/wcs-1.9.0",
                "ASDF class (gwcs/wcs-1.9.0) unsupported minor version number 9 (should be at \
                 least 4).",
            ),
            (
                "gwcs/wcs-1.x",
                "ASDF class (gwcs/wcs-1.x) has unexpected version number format.",
            ),
            ("gwcs/wcs", "ASDF class (gwcs/wcs) has no version number."),
        ];
        for (class, text) in cases {
            let err = is_a_error(class, "wcs");
            assert_eq!(err.code(), ErrorCode::Basdf, "{class}");
            assert_eq!(err.message(), format!("astRead(YamlChan): {text}"));
        }
    }

    #[test]
    fn a_matching_class_with_a_refused_version_passes_its_test() {
        for (class, passed) in [
            ("asdf/transform/shift-9.2.0", true),
            ("asdf/transform/shift-1.9.0", true),
            ("asdf/transform/shift-1.x", true),
            ("asdf/transform/shift", false),
        ] {
            let km = tree(&format!("x: !<tag:stsci.edu:{class}> {{a: 1}}"));
            let e = is_a(sub(&km, "x"), "transform").unwrap_err();
            assert_eq!(e.passed, passed, "{class}");
        }
    }

    #[test]
    fn a_frame_with_no_version_is_reported_twice() {
        let e = is_a_frame("gwcs/frame").unwrap_err();
        assert!(!e.passed);
        assert_eq!(
            e.err.message(),
            "astRead(YamlChan): ASDF class (gwcs/frame) has no version number."
        );
        assert_eq!(
            e.err.context(),
            ["astRead(YamlChan): ASDF class (gwcs/frame) has no version number."]
        );
        let e = is_a_frame("gwcs/frame-9.0.0").unwrap_err();
        assert!(e.passed);
        assert!(e.err.context().is_empty());
    }

    #[test]
    fn a_class_with_no_version_is_refused_by_any_test() {
        let err = is_a_error("gwcs/step", "wcs");
        assert_eq!(
            err.message(),
            "astRead(YamlChan): ASDF class (gwcs/step) has no version number."
        );
    }

    #[test]
    fn the_class_tests_match_the_whole_name() {
        assert!(!is_a_leaf(&FRAME2D, "gwcs/frame-1.0.0").unwrap());
        assert!(is_a_leaf(&FRAME2D, "gwcs/FRAME2D-1.0.0").unwrap());
        assert!(!is_a_leaf(&FK4, "astropy/coordinates/frames/fk-1.0.0").unwrap());
        assert!(!is_a_leaf(&FK4, "astropy/coordinates/frames/fk5-1.0.0").unwrap());
        assert!(!is_a_leaf(&SHIFT, "asdf/transform/shif-1.2.0").unwrap());
        assert!(!is_a_leaf(&SHIFT, "asdf/transform/shiftx-1.2.0").unwrap());
        assert!(is_a_leaf(&EARTH_LOCATION, "astropy/coordinates/earthlocation-1.0.0").unwrap());
    }

    #[test]
    fn frame_and_baseframe_refuse_an_older_minor_version() {
        assert!(is_a_frame("gwcs/frame-1.0.0").unwrap());
        assert!(is_a_frame("gwcs/celestial_frame-1.2.0").unwrap());
        assert!(is_a_baseframe("astropy/coordinates/frames/icrs-1.1.0").unwrap());
        assert!(is_a_baseframe("astropy/coordinates/frames/baseframe-1.3.0").unwrap());
        assert!(!is_a_frame("gwcs/step-1.0.0").unwrap());
    }

    #[test]
    fn a_tag_of_another_authority_is_refused() {
        let km = tree("x: !<tag:example.org:thing-1.0.0> {a: 1}");
        let err = is_a(sub(&km, "x"), "wcs").unwrap_err().err;
        assert_eq!(err.code(), ErrorCode::Basdf);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): ASDFclass (tag:example.org:thing-1.0.0) has wrong prefix: \
             should be 'tag:stsci.edu:...' or 'tag:astropy.org:...'"
        );
    }

    #[test]
    fn an_untagged_mapping_is_of_no_class() {
        let km = tree("x: {a: 1}");
        assert_eq!(get_asdf_class(sub(&km, "x")).unwrap(), "");
        assert!(!is_a(sub(&km, "x"), "wcs").unwrap());
    }

    #[test]
    fn get0_a_reports_an_absent_or_wrong_property() {
        let km = tree(
            "x: !s!gwcs/step-1.3.0 {frame: !s!gwcs/frame-1.0.0 {name: f}, n: 1}\n\
             y: {frame: !s!gwcs/frame-1.0.0 {name: f}}",
        );
        let x = sub(&km, "x");
        assert!(get0_a(x, "transform", true, None).unwrap().is_none());
        let err = get0_a(x, "transform", false, None).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Failed to find property 'transform' in a 'gwcs/step-1.3.0'."
        );
        assert!(get0_a(x, "frame", false, Some("frame")).unwrap().is_some());
        let err = get0_a(x, "frame", false, Some("transform")).unwrap_err();
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Property 'frame' in a 'gwcs/step-1.3.0' has class \
             'gwcs/frame-1.0.0' which is not of the required class 'transform'."
        );
        let err = get0_a(sub(&km, "y"), "frame", false, Some("transform")).unwrap_err();
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Property 'frame' has class 'gwcs/frame-1.0.0' which is not of \
             the required class 'transform'."
        );
        // A scalar is refused by the KeyMap.
        assert!(get0_a(x, "n", false, None).is_err());
    }

    #[test]
    fn get0_c_and_get0_d_report_a_wrong_type_under_their_own_code() {
        let km = tree("x: !s!gwcs/step-1.3.0 {s: text, n: [1, 2], q: 2.5}");
        let x = sub(&km, "x");
        assert_eq!(
            get0_c(x, "s", false, None).unwrap().as_deref(),
            Some("text")
        );
        assert_eq!(
            get0_c(x, "z", true, Some("d")).unwrap().as_deref(),
            Some("d")
        );
        assert_eq!(get0_d(x, "q", false, 0.0).unwrap(), 2.5);
        assert_eq!(get0_d(x, "z", true, 7.0).unwrap(), 7.0);

        let err = get0_d(x, "s", false, 0.0).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.context().last().map(String::as_str),
            Some("astRead(YamlChan): Failed to find property 's' in a '(null)'.")
        );
        let err = get0_d(x, "s", true, 0.0).unwrap_err();
        assert_ne!(err.code(), ErrorCode::Byaml);
    }

    #[test]
    fn get0_i_reads_an_integer() {
        let km = tree("x: !s!gwcs/step-1.3.0 {n: 4}");
        let x = sub(&km, "x");
        assert_eq!(get0_i(x, "n", false, 0).unwrap(), 4);
        assert_eq!(get0_i(x, "m", true, 9).unwrap(), 9);
        assert_eq!(
            get0_i(x, "m", false, 9).unwrap_err().code(),
            ErrorCode::Byaml
        );
    }

    #[test]
    fn get1_getters_truncate_and_check_lengths() {
        let km = tree("x: !s!gwcs/step-1.3.0 {d: [1, 2, 3], s: [a, b], e: ['', ''], i: [4, 5]}");
        let x = sub(&km, "x");
        assert_eq!(get1_d(x, "d", false, 2).unwrap(), Some(vec![1.0, 2.0]));
        assert_eq!(
            get1_d(x, "d", false, -3).unwrap(),
            Some(vec![1.0, 2.0, 3.0])
        );
        assert_eq!(get1_i(x, "i", false, 10).unwrap(), Some(vec![4, 5]));
        assert_eq!(
            get1_c(x, "s", false, -2).unwrap(),
            Some(vec!["a".to_string(), "b".to_string()])
        );
        // Strings of no characters count as absent.
        assert_eq!(get1_c(x, "e", true, 2).unwrap(), None);
        assert_eq!(
            get1_c(x, "e", false, 2).unwrap_err().code(),
            ErrorCode::Byaml
        );
        assert_eq!(get1_d(x, "z", true, 2).unwrap(), None);
    }

    #[test]
    fn the_wrong_length_message_swaps_its_numbers() {
        let km = tree("x: !s!gwcs/step-1.3.0 {i: [4, 5]}");
        let err = get1_i(sub(&km, "x"), "i", false, -3).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Byaml);
        assert_eq!(
            err.message(),
            "astRead(YamlChan): Property 'i' in a 'gwcs/step-1.3.0' has wrong length (is 3, \
             should be 2)."
        );
    }

    #[test]
    fn get1_a_reads_a_sequence_of_mappings() {
        let km = tree("x: !s!gwcs/wcs-1.4.0 {steps: [{a: 1}, {a: 2}], n: [1, 2]}");
        let x = sub(&km, "x");
        assert_eq!(get1_a(x, "steps", false, 5).unwrap().unwrap().len(), 2);
        assert_eq!(get1_a(x, "steps", false, 1).unwrap().unwrap().len(), 1);
        assert!(get1_a(x, "n", false, 2).is_err());
    }
}
