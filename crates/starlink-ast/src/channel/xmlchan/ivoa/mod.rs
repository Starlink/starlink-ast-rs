// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Reading Objects from the IVOA (STC-X) format of an [`XmlChan`]: which
//! elements are IVOA, the STC-X version their namespace names, the reader
//! of each element that makes an Object, and the reporting and value
//! parsing the readers share.
//!
//! An element is IVOA when its namespace URI holds `STC`, `stc`, `IVOA` or
//! `ivoa`.
//! Ten element names make an Object: `STCResourceProfile`,
//! `SearchLocation`, `CatalogEntryLocation`, `ObservationLocation`,
//! `ObsDataLocation`, `AstroCoordSystem`, `TimeFrame`, `SpaceFrame`,
//! `SpectralFrame` and `RedshiftFrame`.
//!
//! A reader reports a condition it meets through [`XmlChan::report`]: a
//! warning is kept with the Channel's warnings, or is an error when Strict
//! is set, and a failure is always an error.

// C: xmlchan.c. `FindIVOAClass` (:4250-4374) is `find_ivoa_class`;
// `Report` (:9017-9076) is `XmlChan::report`; `ScanIVOAElement`
// (:9077-9280) is `scan_ivoa_element`, whose result is owned, so
// `FreeIVOAScan` (:4648) has no counterpart. The value helpers are
// `FindElement` (:4156), `ElemValueD` (:3663), `ElemListD` (:3525),
// `AttrValueD` (:2249), `AttrValueI` (:2329), `AttrValueB` (:2407) and
// `FillAndLims` (:3984).
//
// `FindAttribute` (:4045) and `FindString` (:4565) are not here: C calls
// `FindAttribute` only from the NATIVE loaders' `Read<Type>` functions
// (:7312, :7429, :7539, :7748), which the port reads through the Node tree
// (`read.rs`), and `FindString` only from the XmlChan loader (:14442),
// which `XmlFormat::from_name` ports. No IVOA reader calls either.
//
// C's `Ustrcmp` (:11892) and `Ustrncmp` (:11977) compare after `toupper`
// in the C locale, which is `eq_ignore_ascii_case` on the whole string or
// on the first `n` bytes.
//
// C formats most report messages with `snprintf` into a 200-byte buffer,
// so a message is cut at 199 bytes; `c_buffer` does that cut.

// The STC-X readers are stubs that call none of the helpers below yet, so
// outside the tests they are dead; the expectation fails once every helper
// has a caller, and is then removed.
#![cfg_attr(not(test), expect(dead_code, reason = "the STC-X readers are stubs"))]

use super::XmlChan;
use super::tree::{XmlElement, XmlItem};
use crate::attributes::sscanf;
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::regions::Region;
use crate::serial::AnyObject;

/// The version of the STC-X schema an IVOA namespace URI names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StcxVersion {
    /// The V1.20 draft, which the readers read.
    V1_20,
    /// STC-X 1.30, the schema of the adopted standard (STC-X 1.33), which
    /// is refused.
    V1_30,
}

/// The STC-X version `uri` names: [`StcxVersion::V1_30`] for a URI holding
/// `stc-v1.30`, [`StcxVersion::V1_20`] for any other IVOA namespace, and
/// `None` for a namespace that is not IVOA.
// The version is the port's own: C (xmlchan.c `FindIVOAClass`, :4314-4325)
// reads every IVOA namespace with its V1.20 readers. `stc-v1.20`,
// `STCcoords/v1.20` and `STCregion/v1.20` name V1.20, and so, as C's
// acceptance, does any other URI holding one of C's four substrings.
pub(crate) fn stcx_version(uri: &str) -> Option<StcxVersion> {
    if !is_ivoa_namespace(uri) {
        None
    } else if uri.contains("stc-v1.30") {
        Some(StcxVersion::V1_30)
    } else {
        Some(StcxVersion::V1_20)
    }
}

/// Whether `uri` is the namespace of an IVOA (STC-X) element: one that
/// holds `STC`, `stc`, `IVOA` or `ivoa`.
// C: xmlchan.c `FindIVOAClass` (:4314-4325).
fn is_ivoa_namespace(uri: &str) -> bool {
    ["STC", "stc", "IVOA", "ivoa"]
        .iter()
        .any(|part| uri.contains(part))
}

/// A function that makes an Object from an IVOA element.
// C: xmlchan.c `IVOAReader`.
pub(crate) type Reader = fn(&mut XmlChan, &XmlElement) -> AstResult<AnyObject>;

/// What [`find_ivoa_class`] finds out about an element.
#[derive(Clone, Copy)]
pub(crate) struct IvoaClass {
    /// Whether the element is in an IVOA namespace.
    pub(crate) is_ivoa: bool,
    /// The STC-X version the namespace names, `None` when it is not IVOA.
    pub(crate) version: Option<StcxVersion>,
    /// The reader that makes an Object from the element, `None` when the
    /// element is not IVOA or its name makes no Object.
    pub(crate) reader: Option<Reader>,
}

/// Whether `elem` is in an IVOA namespace, the version that namespace names
/// and, for an IVOA element whose name makes an Object, its reader.
// C: xmlchan.c `FindIVOAClass` (:4250-4374). The names are compared with
// strcmp; C tests `RedshiftFrame` twice (:4361-4366).
pub(crate) fn find_ivoa_class(elem: &XmlElement) -> IvoaClass {
    let uri = elem.namespace.as_deref();
    let is_ivoa = uri.is_some_and(is_ivoa_namespace);
    let mut reader: Option<Reader> = None;
    if is_ivoa {
        reader = match elem.name.as_str() {
            "STCResourceProfile" => Some(stc_metadata_reader),
            "SearchLocation" => Some(stc_metadata_reader),
            "CatalogEntryLocation" => Some(stc_metadata_reader),
            "ObservationLocation" => Some(stc_metadata_reader),
            "ObsDataLocation" => Some(obs_data_location_reader),
            "AstroCoordSystem" => Some(astro_coord_system_reader),
            "TimeFrame" => Some(time_frame_reader),
            "SpaceFrame" => Some(space_frame_reader),
            "SpectralFrame" => Some(spectral_frame_reader),
            "RedshiftFrame" => Some(redshift_frame_reader),
            _ => None,
        };
    }
    IvoaClass {
        is_ivoa,
        version: uri.and_then(stcx_version),
        reader,
    }
}

/// The error of an element whose reader is not ported: the error C gives
/// for an IVOA element it has no reader for.
// C: xmlchan.c:5392-5396.
pub(crate) fn no_reader(elem: &XmlElement) -> AstError {
    AstError::new(
        ErrorCode::Inter,
        format!(
            "astRead(XmlChan): MakeAstFromIVOA does not support IVOA class \"{}\" \
             (internal AST programming error).",
            elem.name
        ),
    )
}

/// The reader of the `STCResourceProfile`, `SearchLocation`,
/// `CatalogEntryLocation` and `ObservationLocation` elements; not yet
/// ported, so it fails with [`ErrorCode::Inter`].
// C: xmlchan.c `StcMetadataReader` (:10547-10947).
fn stc_metadata_reader(_chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Err(no_reader(elem))
}

/// The reader of the `ObsDataLocation` element; not yet ported, so it fails
/// with [`ErrorCode::Inter`].
// C: xmlchan.c `ObsDataLocationReader` (:5747-5830).
fn obs_data_location_reader(_chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Err(no_reader(elem))
}

/// The reader of the `AstroCoordSystem` element; not yet ported, so it
/// fails with [`ErrorCode::Inter`].
// C: xmlchan.c `AstroCoordSystemReader` (:1769-1922).
fn astro_coord_system_reader(_chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Err(no_reader(elem))
}

/// The reader of the `TimeFrame` element; not yet ported, so it fails with
/// [`ErrorCode::Inter`].
// C: xmlchan.c `TimeFrameReader` (:11107-11199).
fn time_frame_reader(_chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Err(no_reader(elem))
}

/// The reader of the `SpaceFrame` element; not yet ported, so it fails with
/// [`ErrorCode::Inter`].
// C: xmlchan.c `SpaceFrameReader` (:9498-9700).
fn space_frame_reader(_chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Err(no_reader(elem))
}

/// The reader of the `SpectralFrame` element; not yet ported, so it fails
/// with [`ErrorCode::Inter`].
// C: xmlchan.c `SpectralFrameReader` (:10122-10232).
fn spectral_frame_reader(_chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Err(no_reader(elem))
}

/// The reader of the `RedshiftFrame` element; not yet ported, so it fails
/// with [`ErrorCode::Inter`].
// C: xmlchan.c `RedshiftFrameReader` (:8101-8255).
fn redshift_frame_reader(_chan: &mut XmlChan, elem: &XmlElement) -> AstResult<AnyObject> {
    Err(no_reader(elem))
}

/// The error a read gives for an element in the namespace `uri` of STC-X
/// 1.30.
pub(crate) fn v1_30_refusal(uri: &str) -> AstError {
    AstError::new(
        ErrorCode::Badin,
        format!(
            "astRead(XmlChan): The document's namespace \"{uri}\" is STC-X 1.30; \
             XmlChan reads only the V1.20 draft of STC-X."
        ),
    )
}

/// How serious a condition a reader reports is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Severity {
    /// The element is read on; the condition is a warning, or an error when
    /// Strict is set.
    Warning,
    /// The element cannot be read; the condition is an error.
    Failure,
}

impl XmlChan {
    /// Report the condition `msg` met in reading `elem`.
    ///
    /// A [`Severity::Warning`], with Strict clear, adds the warning
    /// `astRead(XmlChan): Warning whilst reading a <name> element: <msg>`
    /// (`an` before a vowel) at level 1, so only when the ReportLevel is at
    /// least 1.
    /// With Strict set, and for a [`Severity::Failure`], the condition is the
    /// error [`ErrorCode::Badin`]
    /// `astRead(XmlChan): Failed to read <tag> element: <msg>`, `<tag>` the
    /// element's opening tag, whatever the ReportLevel.
    // C: xmlchan.c `Report` (:9017-9076). Its RESET severity has no caller;
    // the warnings are cleared at the start of every read. The article is
    // C's `ANA` macro (:223), for which an empty name, whose first byte is
    // the terminating NUL that strchr finds, takes "an".
    pub(crate) fn report(
        &mut self,
        elem: &XmlElement,
        severity: Severity,
        msg: &str,
    ) -> AstResult<()> {
        if severity == Severity::Warning && !self.base.config.strict() {
            let name = elem.name.as_str();
            let article = match name.as_bytes().first() {
                None
                | Some(b'A' | b'a' | b'E' | b'e' | b'I' | b'i' | b'O' | b'o' | b'U' | b'u') => "an",
                Some(_) => "a",
            };
            let text =
                format!("astRead(XmlChan): Warning whilst reading {article} {name} element: {msg}");
            self.base.add_warning("XmlChan", 1, &text, "astRead")
        } else {
            Err(AstError::new(
                ErrorCode::Badin,
                format!(
                    "astRead(XmlChan): Failed to read {} element: {msg}",
                    get_tag(elem)
                ),
            ))
        }
    }
}

/// The opening tag of `elem` as C's `astXmlGetTag` gives it: a tag longer
/// than 200 bytes is cut to its first 197 bytes and `...`.
// C: xml.c `astXmlGetTag` (:2081), which copies `FormatTag` into a static
// buffer of AST__XML_GETTAG_BUFF_LEN (200) bytes. The cut falls back to
// the start of a character it would split.
pub(super) fn get_tag(elem: &XmlElement) -> String {
    const LEN: usize = 200;
    let tag = elem.tag();
    if tag.len() > LEN {
        format!("{}...", truncate_bytes(&tag, LEN - 3))
    } else {
        tag
    }
}

/// `text` cut to at most `n` bytes, falling back to the start of a
/// character the cut would split.
fn truncate_bytes(text: &str, n: usize) -> &str {
    if text.len() <= n {
        return text;
    }
    let mut end = n;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `text` as C's `snprintf` leaves it in a buffer of `size` bytes: cut to
/// at most `size - 1` bytes.
fn c_buffer(text: String, size: usize) -> String {
    match truncate_bytes(&text, size - 1).len() {
        n if n == text.len() => text,
        n => text[..n].to_string(),
    }
}

/// An item of content as a report quotes it: formatted as XML and cut to
/// 30 bytes.
// C: xmlchan.c:3648-3649, :9238-9239 and :10704-10705, `astXmlFormat` then
// `text[ 30 ] = 0`.
fn quoted_item(item: &XmlItem) -> String {
    truncate_bytes(&item.format(), 30).to_string()
}

/// The sub-elements of an element that [`scan_ivoa_element`] found, by the
/// index of the name, or set of names, they were found under.
pub(crate) struct IvoaScan<'a> {
    /// The elements found under each name, in document order.
    pub(crate) el: Vec<Vec<&'a XmlElement>>,
}

impl<'a> IvoaScan<'a> {
    /// The number of elements found under name `j`.
    pub(crate) fn count(&self, j: usize) -> usize {
        self.el[j].len()
    }
}

/// The sub-elements of `elem` under each of `names`, which it must hold at
/// least `min` and should hold at most `max` of.
///
/// Each name is one element name, or several separated by `|`, which then
/// count together.
/// Content that is not one of the named elements, a comment or white space
/// is reported as a warning, and so is a name found more than `max` times;
/// a name found fewer than `min` times is a failure.
///
/// # Errors
///
/// [`ErrorCode::Badin`] from [`XmlChan::report`].
// C: xmlchan.c `ScanIVOAElement` (:9077-9280). A name is matched at the
// first place `strstr` finds it in the string of names, as C matches it.
pub(crate) fn scan_ivoa_element<'a>(
    chan: &mut XmlChan,
    elem: &'a XmlElement,
    names: &[&str],
    min: &[usize],
    max: &[usize],
) -> AstResult<IvoaScan<'a>> {
    debug_assert!(names.len() == min.len() && names.len() == max.len());
    let n = names.len();
    let mut result = IvoaScan {
        el: vec![Vec::new(); n],
    };
    for i in 0..elem.nitem() {
        let item = elem.item(i);
        let mut known = false;
        if let XmlItem::Element(child) = item {
            let name = child.name.as_str();
            let l = name.len();
            let mut j = 0;
            while j < n {
                if let Some(at) = names[j].find(name) {
                    let after = names[j].as_bytes().get(at + l).copied();
                    let ends = after.is_none() || after == Some(b'|');
                    if at == 0 {
                        if ends {
                            known = true;
                            break;
                        }
                    } else if names[j].as_bytes()[at - 1] == b'|' && ends {
                        known = true;
                        break;
                    }
                }
                j += 1;
            }
            if known {
                result.el[j].push(child);
            }
        }
        if !known && !matches!(item, XmlItem::Comment(_)) && !item.is_white() {
            let text = quoted_item(item);
            let buff = c_buffer(
                format!("contains the following which is being ignored: \"{text}\""),
                200,
            );
            chan.report(elem, Severity::Warning, &buff)?;
        }
    }
    for j in 0..n {
        let count = result.count(j);
        if count < min[j] {
            let w1 = if count == 1 { "element" } else { "elements" };
            let w2 = if min[j] == 1 { "is" } else { "are" };
            let buff = c_buffer(
                format!(
                    "contains {count} <{}> {w1} but at least {} {w2} needed",
                    names[j], min[j]
                ),
                200,
            );
            chan.report(elem, Severity::Failure, &buff)?;
        } else if count > max[j] {
            let w1 = if count == 1 { "element" } else { "elements" };
            let w2 = if max[j] == 1 { "is" } else { "are" };
            let buff = c_buffer(
                format!(
                    "contains {count} <{}> {w1} but no more than {} {w2} allowed \
                     (only the first will be used)",
                    names[j], max[j]
                ),
                200,
            );
            chan.report(elem, Severity::Warning, &buff)?;
        }
    }
    Ok(result)
}

/// The first element of `elem`'s content named `name`, or `None`; a second
/// such element is reported as a warning, once.
///
/// # Errors
///
/// [`ErrorCode::Badin`] from [`XmlChan::report`].
// C: xmlchan.c `FindElement` (:4156-4249).
pub(crate) fn find_element<'a>(
    chan: &mut XmlChan,
    elem: &'a XmlElement,
    name: &str,
) -> AstResult<Option<&'a XmlElement>> {
    let mut result = None;
    let mut warned = false;
    for item in &elem.items {
        if let XmlItem::Element(child) = item
            && child.name == name
        {
            if result.is_none() {
                result = Some(child);
            } else if !warned {
                warned = true;
                let buff = c_buffer(
                    format!(
                        "contains more than one {name} element. The second and \
                         subsequent such elements will be ignored"
                    ),
                    200,
                );
                chan.report(elem, Severity::Warning, &buff)?;
            }
        }
    }
    Ok(result)
}

/// The number the attribute `name` of `elem` holds, or `def` when it has
/// no such attribute.
///
/// A value that does not read as a number from start to end is reported as
/// a warning; the number read from its start, if any, is still returned,
/// and `def` otherwise.
///
/// # Errors
///
/// [`ErrorCode::Badin`] from [`XmlChan::report`].
// C: xmlchan.c `AttrValueD` (:2249-2328), `astSscanf( value, " %lf %n" )`.
pub(crate) fn attr_value_d(
    chan: &mut XmlChan,
    elem: &XmlElement,
    name: &str,
    def: f64,
) -> AstResult<f64> {
    let mut result = def;
    if let Some(value) = elem.attribute(name) {
        let scan = sscanf(value, " %lf %n");
        if scan.ret == 1 {
            result = scan.double(0);
        }
        if scan.ret != 1 || scan.count(1) < value.len() {
            let buff = c_buffer(format!("contains a bad <{name}> value: \"{value}\""), 200);
            chan.report(elem, Severity::Warning, &buff)?;
        }
    }
    Ok(result)
}

/// The integer the attribute `name` of `elem` holds, or `def` when it has
/// no such attribute.
///
/// A value that does not read as an integer from start to end is reported
/// as a warning; the integer read from its start, if any, is still
/// returned, and `def` otherwise.
///
/// # Errors
///
/// [`ErrorCode::Badin`] from [`XmlChan::report`].
// C: xmlchan.c `AttrValueI` (:2329-2406), `astSscanf( value, " %d %n" )`.
pub(crate) fn attr_value_i(
    chan: &mut XmlChan,
    elem: &XmlElement,
    name: &str,
    def: i32,
) -> AstResult<i32> {
    let mut result = def;
    if let Some(value) = elem.attribute(name) {
        let scan = sscanf(value, " %d %n");
        if scan.ret == 1 {
            result = scan.int(0);
        }
        if scan.ret != 1 || scan.count(1) < value.len() {
            let buff = c_buffer(format!("contains a bad <{name}> value: \"{value}\""), 200);
            chan.report(elem, Severity::Warning, &buff)?;
        }
    }
    Ok(result)
}

/// The truth value the attribute `name` of `elem` holds, or `def` when it
/// has no such attribute.
///
/// A value is true when it is `true`, `TRUE`, `yes`, `YES` or `1`, or the
/// start of one of them, and otherwise false when it is `false`, `FALSE`,
/// `no`, `NO` or `0`, or the start of one of them; any other value is
/// reported as a warning and gives `def`.
/// An empty value is the start of `true`, so true.
///
/// # Errors
///
/// [`ErrorCode::Badin`] from [`XmlChan::report`].
// C: xmlchan.c `AttrValueB` (:2407-2510); `strstr( truestr[ i ], value )
// == truestr[ i ]` holds when the value starts the string.
pub(crate) fn attr_value_b(
    chan: &mut XmlChan,
    elem: &XmlElement,
    name: &str,
    def: bool,
) -> AstResult<bool> {
    const TRUESTR: [&str; 5] = ["true", "TRUE", "yes", "YES", "1"];
    const FALSESTR: [&str; 5] = ["false", "FALSE", "no", "NO", "0"];
    let mut result = def;
    if let Some(value) = elem.attribute(name) {
        if TRUESTR.iter().any(|t| t.starts_with(value)) {
            result = true;
        } else if FALSESTR.iter().any(|f| f.starts_with(value)) {
            result = false;
        } else {
            result = def;
            let buff = c_buffer(format!("contains a bad <{name}> value: \"{value}\""), 200);
            chan.report(elem, Severity::Warning, &buff)?;
        }
    }
    Ok(result)
}

/// The number `elem` holds as its one item of character data, white space
/// around it allowed.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], when the element's
/// content is not one number.
// C: xmlchan.c `ElemValueD` (:3663-3735). C returns `def` after the
// failure, which is an error here.
pub(crate) fn elem_value_d(chan: &mut XmlChan, elem: &XmlElement, def: f64) -> AstResult<f64> {
    let mut result = def;
    let mut ok = false;
    if let Some(value) = elem.text() {
        let scan = sscanf(value, " %lf %n");
        if scan.ret == 1 {
            result = scan.double(0);
        }
        ok = scan.ret == 1 && scan.count(1) >= value.len();
    }
    if !ok {
        chan.report(
            elem,
            Severity::Failure,
            "does not contain a floating point value",
        )?;
        result = def;
    }
    Ok(result)
}

/// Read up to `vals.len()` numbers from the character data of `elem` into
/// `vals`, returning how many were read.
///
/// More numbers than `vals` holds are reported as a warning, once, and the
/// rest ignored; content that is neither character data, white space nor a
/// comment is reported as a warning and ignored.
///
/// # Errors
///
/// [`ErrorCode::Badin`], through [`XmlChan::report`], for text that is not
/// a number, and from the warnings.
// C: xmlchan.c `ElemListD` (:3525-3662). `astChrLen` is the length
// without trailing white space.
pub(crate) fn elem_list_d(
    chan: &mut XmlChan,
    elem: &XmlElement,
    vals: &mut [f64],
) -> AstResult<usize> {
    let n = vals.len();
    let mut result = 0;
    let mut rep = false;
    for i in 0..elem.nitem() {
        let item = elem.item(i);
        if item.is_black() {
            let XmlItem::Text(value) = item else {
                unreachable!("character data")
            };
            let l = value.trim_end_matches(is_c_space).len();
            let mut p = 0;
            while p < l {
                let scan = sscanf(&value[p..], " %lf %n");
                if scan.ret == 1 {
                    if result < n {
                        vals[result] = scan.double(0);
                        result += 1;
                        p += scan.count(1);
                    } else {
                        if !rep {
                            rep = true;
                            let buff = if n > 1 {
                                format!(
                                    "contains more than {n} values - extra values will be ignored"
                                )
                            } else {
                                "contains more than 1 value - extra values will be ignored"
                                    .to_string()
                            };
                            chan.report(elem, Severity::Warning, &buff)?;
                        }
                        break;
                    }
                } else {
                    chan.report(elem, Severity::Failure, "contains a non-numerical value")?;
                    break;
                }
            }
        } else if !item.is_white() && !matches!(item, XmlItem::Comment(_)) {
            let text = quoted_item(item);
            let buff = c_buffer(
                format!("contains the following which is being ignored: \"{text}\""),
                200,
            );
            chan.report(elem, Severity::Warning, &buff)?;
        }
    }
    Ok(result)
}

/// Whether `c` is white space as C's `isspace` sees it.
fn is_c_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r')
}

/// Give `new` the fill factor of `elem`'s `fill_factor` attribute, and make
/// it open when `elem`'s `lo_include` or `hi_include` is `false`.
///
/// # Errors
///
/// [`ErrorCode::Badin`] from [`XmlChan::report`], and the error of setting
/// the fill factor.
// C: xmlchan.c `FillAndLims` (:3984-4044).
pub(crate) fn fill_and_lims(
    chan: &mut XmlChan,
    elem: &XmlElement,
    new: &mut dyn Region,
) -> AstResult<()> {
    let ff = attr_value_d(chan, elem, "fill_factor", BAD_VALUE)?;
    if ff != BAD_VALUE {
        new.set_fill_factor(ff)?;
    }
    if elem.attribute("lo_include") == Some("false") {
        new.set_closed(false);
    }
    if elem.attribute("hi_include") == Some("false") {
        new.set_closed(false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::channel::base::ChannelBase;
    use crate::channel::xmlchan::XMLNS;
    use crate::channel::xmlchan::tree::{ReadContext, read_usable_element};
    use crate::frames::BasicFrameBuilder;
    use crate::regions::NullRegionBuilder;

    /// The STC-X 1.20 namespaces the teststc documents declare.
    const V1_20_URIS: [&str; 3] = [
        "http://www.ivoa.net/xml/STC/stc-v1.20.xsd",
        "http://www.ivoa.net/xml/STC/STCcoords/v1.20",
        "http://www.ivoa.net/xml/STC/STCregion/v1.20",
    ];

    /// The first element named `name` in `text`, read as an XmlChan reads
    /// it, searching inside the elements around it.
    fn element(text: &str, name: &str) -> XmlElement {
        let base = ChannelBase::with_string_source(text);
        let mut context = ReadContext::default();
        read_usable_element(&base, &mut context, true, &mut |e| e.name == name)
            .expect("read")
            .expect("the element")
    }

    /// `content` inside a wrapper declaring the STC-X 1.20 namespace as the
    /// default, so that its elements are in it but declare nothing.
    fn in_stc(content: &str) -> String {
        format!("<w xmlns=\"{}\">{content}</w>", V1_20_URIS[0])
    }

    /// The text of `tests/fixtures/xml/ivoa/<name>`.
    fn fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/xml/ivoa")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    #[test]
    fn stcx_version_of_the_three_v1_20_uris_and_the_loose_match() {
        for uri in V1_20_URIS {
            assert_eq!(stcx_version(uri), Some(StcxVersion::V1_20), "{uri}");
        }
        // Any other URI holding one of C's four substrings is read as C
        // reads it, by the V1.20 readers.
        for uri in [
            "urn:STC",
            "urn:stc",
            "urn:IVOA",
            "urn:ivoa",
            "http://www.ivoa.net/xml/STC/stc-v1.33.xsd",
        ] {
            assert_eq!(stcx_version(uri), Some(StcxVersion::V1_20), "{uri}");
        }
    }

    #[test]
    fn stcx_version_of_the_v1_30_schema() {
        assert_eq!(
            stcx_version("http://www.ivoa.net/xml/STC/stc-v1.30.xsd"),
            Some(StcxVersion::V1_30)
        );
    }

    #[test]
    fn stcx_version_of_the_ast_namespace_is_none() {
        assert_eq!(stcx_version(XMLNS), None);
        assert_eq!(stcx_version("http://example.org/Ivoa/Stc"), None);
    }

    #[test]
    fn find_ivoa_class_names_the_ten_reader_elements_and_no_other() {
        let readers = [
            "STCResourceProfile",
            "SearchLocation",
            "CatalogEntryLocation",
            "ObservationLocation",
            "ObsDataLocation",
            "AstroCoordSystem",
            "TimeFrame",
            "SpaceFrame",
            "SpectralFrame",
            "RedshiftFrame",
        ];
        for name in readers {
            let elem = element(&in_stc(&format!("<{name}/>")), name);
            let class = find_ivoa_class(&elem);
            assert!(class.is_ivoa, "{name}");
            assert_eq!(class.version, Some(StcxVersion::V1_20), "{name}");
            let reader = class
                .reader
                .unwrap_or_else(|| panic!("{name} has a reader"));
            // Every reader is a stub, failing as C does for a class it has no
            // reader for.
            let err = reader(&mut XmlChan::new(), &elem).expect_err(name);
            assert_eq!(err.code(), ErrorCode::Inter, "{name}");
            assert_eq!(
                err.message(),
                format!(
                    "astRead(XmlChan): MakeAstFromIVOA does not support IVOA class \
                     \"{name}\" (internal AST programming error)."
                )
            );
            // The same name outside an IVOA namespace is not IVOA.
            let elem = element(&format!("<{name}/>"), name);
            let class = find_ivoa_class(&elem);
            assert!(!class.is_ivoa && class.version.is_none() && class.reader.is_none());
        }
        // Names are compared exactly.
        for name in ["AstroCoords", "Frame", "stcresourceprofile", "Foo"] {
            let elem = element(&in_stc(&format!("<{name}/>")), name);
            let class = find_ivoa_class(&elem);
            assert!(class.is_ivoa, "{name}");
            assert!(class.reader.is_none(), "{name}");
        }
    }

    #[test]
    fn report_warning_adds_the_text_with_the_article() {
        let mut chan = XmlChan::new();
        let position = element(&in_stc("<Position2D/>"), "Position2D");
        let error = element(&in_stc("<Error2/>"), "Error2");
        chan.report(&position, Severity::Warning, "msg")
            .expect("warning");
        chan.report(&error, Severity::Warning, "msg")
            .expect("warning");
        assert_eq!(
            chan.base.warnings,
            [
                "astRead(XmlChan): Warning whilst reading a Position2D element: msg",
                "astRead(XmlChan): Warning whilst reading an Error2 element: msg",
            ]
        );
    }

    #[test]
    fn report_warning_with_strict_fails_with_the_opening_tag() {
        let mut chan = XmlChan::new();
        chan.base.config.set_strict(true);
        let elem = element(
            &in_stc("<Position2D unit=\"deg\"><Name>x</Name></Position2D>"),
            "Position2D",
        );
        let err = chan
            .report(&elem, Severity::Warning, "msg")
            .expect_err("strict");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Failed to read <Position2D unit=\"deg\"> element: msg"
        );
        assert!(chan.base.warnings.is_empty());
    }

    #[test]
    fn report_failure_fails_whether_or_not_strict() {
        let elem = element(&in_stc("<Circle/>"), "Circle");
        for strict in [false, true] {
            let mut chan = XmlChan::new();
            chan.base.config.set_strict(strict);
            let err = chan
                .report(&elem, Severity::Failure, "msg")
                .expect_err("failure");
            assert_eq!(err.code(), ErrorCode::Badin);
            assert_eq!(
                err.message(),
                "astRead(XmlChan): Failed to read <Circle/> element: msg"
            );
            assert!(chan.base.warnings.is_empty());
        }
    }

    /// C's `Report` tests Strict before it calls `AddWarning`, so with Strict
    /// set a warning is an error whatever the ReportLevel; without Strict,
    /// `AddWarning` keeps nothing at ReportLevel 0.
    #[test]
    fn report_warning_at_report_level_0_adds_nothing_but_still_fails_when_strict() {
        let elem = element(&in_stc("<Circle/>"), "Circle");
        let mut chan = XmlChan::new();
        chan.base.config.set_report_level(0);
        chan.report(&elem, Severity::Warning, "msg")
            .expect("no error");
        assert!(chan.base.warnings.is_empty());
        chan.base.config.set_strict(true);
        let err = chan
            .report(&elem, Severity::Warning, "msg")
            .expect_err("strict");
        assert_eq!(err.code(), ErrorCode::Badin);
        assert!(chan.base.warnings.is_empty());
    }

    #[test]
    fn a_tag_longer_than_200_bytes_is_cut_in_a_report() {
        let unit = "x".repeat(300);
        let elem = element(&in_stc(&format!("<Circle unit=\"{unit}\"/>")), "Circle");
        let mut chan = XmlChan::new();
        let err = chan
            .report(&elem, Severity::Failure, "msg")
            .expect_err("failure");
        let tag = format!(
            "<Circle unit=\"{}...",
            &unit[..197 - "<Circle unit=\"".len()]
        );
        assert_eq!(tag.len(), 200);
        assert_eq!(
            err.message(),
            format!("astRead(XmlChan): Failed to read {tag} element: msg")
        );
    }

    /// The names, minima and maxima of C's `Position2DReader`
    /// (xmlchan.c:6634-6652).
    const POSITION2D_NAMES: [&str; 6] = [
        "Name",
        "Error2|Error2PA",
        "Value2",
        "Resolution2|Resolution2PA",
        "Size2|Size2PA",
        "PixSize2|PixSize2PA",
    ];
    const POSITION2D_MIN: [usize; 6] = [1, 0, 0, 0, 0, 0];
    const POSITION2D_MAX: [usize; 6] = [1, 2, 1, 2, 2, 2];

    #[test]
    fn scan_gives_no_warning_for_two_sizes_and_report_quotes_the_position2d_text() {
        let elem = element(&fixture("teststc-eg1.xml"), "Position2D");
        let mut chan = XmlChan::new();
        let scan = scan_ivoa_element(
            &mut chan,
            &elem,
            &POSITION2D_NAMES,
            &POSITION2D_MIN,
            &POSITION2D_MAX,
        )
        .expect("scan");
        assert_eq!(
            (0..6).map(|j| scan.count(j)).collect::<Vec<_>>(),
            [1, 1, 0, 1, 2, 0]
        );
        assert!(chan.base.warnings.is_empty());
        // Source lines are joined with nothing between them.
        assert_eq!(scan.el[4][1].text(), Some("\t\t\t\t4000 4000\t\t\t"));
        // C: xmlchan.c:6824-6828, the warning `Position2DReader` gives for
        // the second Size.
        if scan.count(4) > 1 {
            chan.report(
                &elem,
                Severity::Warning,
                "contains more than one <Size> element. AST can only use the first",
            )
            .expect("warning");
        }
        assert_eq!(
            chan.base.warnings,
            [
                "astRead(XmlChan): Warning whilst reading a Position2D element: contains more \
                 than one <Size> element. AST can only use the first"
            ]
        );
    }

    #[test]
    fn scan_reports_unknown_content_and_counts_as_c_does() {
        let elem = element(
            &in_stc(
                "<Position2D><!-- c --><Name>a</Name> text <Foo>long content of foo</Foo>\
                 <Value2/><Value2/><Error2PA/></Position2D>",
            ),
            "Position2D",
        );
        let mut chan = XmlChan::new();
        let scan = scan_ivoa_element(
            &mut chan,
            &elem,
            &POSITION2D_NAMES,
            &POSITION2D_MIN,
            &POSITION2D_MAX,
        )
        .expect("scan");
        assert_eq!(scan.count(1), 1);
        assert_eq!(scan.count(2), 2);
        let w = "astRead(XmlChan): Warning whilst reading a Position2D element: ";
        assert_eq!(
            chan.base.warnings,
            [
                format!("{w}contains the following which is being ignored: \" text \""),
                format!(
                    "{w}contains the following which is being ignored: \
                     \"<Foo>long content of foo</Foo>\""
                ),
                format!(
                    "{w}contains 2 <Value2> elements but no more than 1 is allowed \
                     (only the first will be used)"
                ),
            ]
        );
        // A name at the start of a set is matched only where strstr first
        // finds it.
        let elem = element(&in_stc("<P><Error2/></P>"), "P");
        let scan =
            scan_ivoa_element(&mut chan, &elem, &["Error2PA|Error2"], &[0], &[1]).expect("scan");
        assert_eq!(scan.count(0), 0);
        // Too few is a failure.
        let elem = element(&in_stc("<Position2D/>"), "Position2D");
        let err = scan_ivoa_element(
            &mut chan,
            &elem,
            &POSITION2D_NAMES,
            &POSITION2D_MIN,
            &POSITION2D_MAX,
        )
        .err()
        .expect("no Name");
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Failed to read <Position2D/> element: contains 0 <Name> \
             elements but at least 1 is needed"
        );
    }

    #[test]
    fn find_element_warns_of_a_second_once() {
        let elem = element(&in_stc("<S><E>1</E><E>2</E><E>3</E></S>"), "S");
        let mut chan = XmlChan::new();
        let found = find_element(&mut chan, &elem, "E").expect("find");
        assert_eq!(found.and_then(XmlElement::text), Some("1"));
        assert_eq!(
            chan.base.warnings,
            [
                "astRead(XmlChan): Warning whilst reading a S element: contains more than one \
                 E element. The second and subsequent such elements will be ignored"
            ]
        );
        assert!(find_element(&mut chan, &elem, "F").expect("find").is_none());
        assert_eq!(elem.child_elements().count(), 3);
    }

    #[test]
    fn element_values_read_as_c_reads_them() {
        let mut chan = XmlChan::new();
        let elem = element(&in_stc("<R> 2.5 </R>"), "R");
        assert_eq!(elem_value_d(&mut chan, &elem, 0.0).expect("value"), 2.5);
        for bad in ["<R>2.5x</R>", "<R/>", "<R>1<!--c--></R>"] {
            let elem = element(&in_stc(bad), "R");
            let err = elem_value_d(&mut chan, &elem, 0.0).expect_err(bad);
            assert!(
                err.message()
                    .ends_with("element: does not contain a floating point value"),
                "{bad}"
            );
        }

        let elem = element(&in_stc("<C> 1 2 <!--c--> 3 </C>"), "C");
        let mut vals = [0.0; 2];
        assert_eq!(elem_list_d(&mut chan, &elem, &mut vals).expect("list"), 2);
        assert_eq!(vals, [1.0, 2.0]);
        assert_eq!(
            chan.base.warnings,
            [
                "astRead(XmlChan): Warning whilst reading a C element: contains more than 2 \
                 values - extra values will be ignored"
            ]
        );
        let elem = element(&in_stc("<C>1 a</C>"), "C");
        let err = elem_list_d(&mut chan, &elem, &mut vals).expect_err("text");
        assert_eq!(
            err.message(),
            "astRead(XmlChan): Failed to read <C> element: contains a non-numerical value"
        );
    }

    #[test]
    fn attribute_values_read_as_c_reads_them() {
        let mut chan = XmlChan::new();
        let elem = element(
            &in_stc("<A d=\" 1.5 \" e=\"2.5x\" i=\"3\" j=\"4.5\" t=\"ye\" f=\"0\" u=\"maybe\"/>"),
            "A",
        );
        assert_eq!(attr_value_d(&mut chan, &elem, "d", 9.0).unwrap(), 1.5);
        assert_eq!(attr_value_d(&mut chan, &elem, "x", 9.0).unwrap(), 9.0);
        // A number at the start of a bad value is still returned.
        assert_eq!(attr_value_d(&mut chan, &elem, "e", 9.0).unwrap(), 2.5);
        assert_eq!(attr_value_i(&mut chan, &elem, "i", 9).unwrap(), 3);
        assert_eq!(attr_value_i(&mut chan, &elem, "j", 9).unwrap(), 4);
        assert!(attr_value_b(&mut chan, &elem, "t", false).unwrap());
        assert!(!attr_value_b(&mut chan, &elem, "f", true).unwrap());
        assert!(attr_value_b(&mut chan, &elem, "u", true).unwrap());
        let w = "astRead(XmlChan): Warning whilst reading an A element: contains a bad";
        assert_eq!(
            chan.base.warnings,
            [
                format!("{w} <e> value: \"2.5x\""),
                format!("{w} <j> value: \"4.5\""),
                format!("{w} <u> value: \"maybe\""),
            ]
        );
    }

    #[test]
    fn a_long_message_is_cut_at_199_bytes() {
        let value = "v".repeat(300);
        let elem = element(&in_stc(&format!("<A d=\"{value}\"/>")), "A");
        let mut chan = XmlChan::new();
        attr_value_d(&mut chan, &elem, "d", 0.0).unwrap();
        let msg = c_buffer(format!("contains a bad <d> value: \"{value}\""), 200);
        assert_eq!(msg.len(), 199);
        assert_eq!(
            chan.base.warnings,
            [format!(
                "astRead(XmlChan): Warning whilst reading an A element: {msg}"
            )]
        );
    }

    #[test]
    fn fill_and_lims_sets_the_fill_factor_and_opens_the_region() {
        let mut chan = XmlChan::new();
        let elem = element(
            &in_stc("<I fill_factor=\"0.5\" lo_include=\"false\"/>"),
            "I",
        );
        let mut region = NullRegionBuilder::new(BasicFrameBuilder::new(1).build().unwrap())
            .build()
            .unwrap();
        fill_and_lims(&mut chan, &elem, &mut region).expect("fill");
        assert_eq!(region.fill_factor(), 0.5);
        assert!(!region.is_closed());

        let elem = element(&in_stc("<I hi_include=\"no\"/>"), "I");
        let mut region = NullRegionBuilder::new(BasicFrameBuilder::new(1).build().unwrap())
            .build()
            .unwrap();
        fill_and_lims(&mut chan, &elem, &mut region).expect("fill");
        assert!(!region.test_fill_factor());
        assert!(region.is_closed());
        assert!(chan.base.warnings.is_empty());
    }

    #[test]
    fn items_format_as_c_formats_them() {
        let elem = element(
            &in_stc("<P a=\"&lt;\">x &amp; y<Q/><![CDATA[c]]><!--m--><?t d?></P>"),
            "P",
        );
        assert_eq!(
            XmlItem::Element(elem.clone()).format(),
            "<P a=\"&lt;\">x &amp; y<Q/><![CDATA[c]]><!--m--><?t d?></P>"
        );
        assert_eq!(elem.nitem(), 5);
        assert!(elem.item(0).is_black());
        assert_eq!(elem.text(), None);
        assert_eq!(elem.attribute("a"), Some("<"));
    }
}
