// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The attributes C's Axis class stores for one axis of a Frame (axis.c):
//! Label, Symbol, Unit, Digits, Format, Direction, Top and Bottom.
//!
//! Each is `None` until set. The defaults are supplied by the Frame that owns
//! the axis, because C's Frame methods substitute their own (`"Axis 1"` for a
//! Label, the Frame's Digits for an axis without its own) rather than the
//! Axis class's.

use crate::error::{AstError, AstResult, ErrorCode};
use crate::serial::Node;

/// The Digits of an Axis object that has none set (axis.c `GetAxisDigits`).
pub(crate) const AXIS_DIGITS: i32 = 7;

/// The values an Axis object's `astGetAxis<attribute>` methods give for the
/// attributes that are not set, which its class decides.
pub(crate) struct AxisValues {
    pub label: String,
    pub symbol: String,
    pub unit: String,
    pub format: String,
    pub direction: bool,
    pub top: f64,
    pub bottom: f64,
}

/// Axis-class attributes of one axis. Mirrors the instance variables of C's
/// `AstAxis` (axis.h).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Axis {
    pub label: Option<String>,
    pub symbol: Option<String>,
    pub unit: Option<String>,
    pub digits: Option<i32>,
    pub format: Option<String>,
    pub direction: Option<bool>,
    pub top: Option<f64>,
    pub bottom: Option<f64>,
    /// The Ident attribute of the Axis object itself, when set. An Axis is
    /// an Object in C, with an ID, an Ident and a UseDefs of its own, which
    /// an attribute string reaches as `Ident(2)`.
    pub ident: Option<String>,
    /// The ID attribute of the Axis object.
    pub id: crate::object_id::ObjectId,
    /// The UseDefs attribute of the Axis object, when set.
    pub use_defs: Option<bool>,
}

#[cfg(feature = "attribute-strings")]
/// The Axis object of one axis of a Frame, for reading.
// C: the AstAxis pointer astGetAxis returns, of class Axis or SkyAxis.
#[derive(Debug, Clone, Copy)]
pub(crate) enum AxisRef<'a> {
    /// A plain Axis.
    Plain(&'a Axis),
    /// A SkyAxis.
    Sky(&'a super::skyaxis::SkyAxis),
}

#[cfg(feature = "attribute-strings")]
impl AxisRef<'_> {
    /// The Axis-class part of the object.
    pub(crate) fn axis(&self) -> &Axis {
        match self {
            AxisRef::Plain(a) => a,
            AxisRef::Sky(s) => &s.axis,
        }
    }
}

#[cfg(feature = "attribute-strings")]
/// The Axis object of one axis of a Frame, for changing.
#[derive(Debug)]
pub(crate) enum AxisMut<'a> {
    /// A plain Axis.
    Plain(&'a mut Axis),
    /// A SkyAxis.
    Sky(&'a mut super::skyaxis::SkyAxis),
}

#[cfg(feature = "attribute-strings")]
impl AxisMut<'_> {
    /// The Axis-class part of the object.
    pub(crate) fn axis_mut(&mut self) -> &mut Axis {
        match self {
            AxisMut::Plain(a) => a,
            AxisMut::Sky(s) => &mut s.axis,
        }
    }

    /// The object for reading.
    pub(crate) fn as_ref(&self) -> AxisRef<'_> {
        match self {
            AxisMut::Plain(a) => AxisRef::Plain(a),
            AxisMut::Sky(s) => AxisRef::Sky(s),
        }
    }
}

#[cfg(feature = "attribute-strings")]
/// An [`AxisRef`] as the hidden `Frame::attr_axis` returns it: the trait is
/// public, so its methods cannot name a type private to the crate.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct AxisHandle<'a>(pub(crate) AxisRef<'a>);

#[cfg(feature = "attribute-strings")]
/// An [`AxisMut`] as the hidden `Frame::attr_axis_mut` returns it.
#[doc(hidden)]
#[derive(Debug)]
pub struct AxisHandleMut<'a>(pub(crate) AxisMut<'a>);

#[cfg(feature = "attribute-strings")]
impl FrameAxis {
    /// This axis as the Axis object an attribute string reaches.
    pub(crate) fn attr_ref(&self) -> AxisHandle<'_> {
        AxisHandle(match self {
            FrameAxis::Plain(a) => AxisRef::Plain(a),
            FrameAxis::Sky(s) => AxisRef::Sky(s),
        })
    }

    /// This axis as the Axis object an attribute string changes.
    pub(crate) fn attr_mut(&mut self) -> AxisHandleMut<'_> {
        AxisHandleMut(match self {
            FrameAxis::Plain(a) => AxisMut::Plain(a),
            FrameAxis::Sky(s) => AxisMut::Sky(s),
        })
    }
}

impl Axis {
    /// The Object and Axis parts of the Axis object's dump (object.c and
    /// axis.c `Dump`), each value active when set and otherwise the one
    /// `values` gives, as the class's `astGetAxis<attribute>` returns it.
    /// Label and Symbol are helpful; the rest are not. The Frame that owns
    /// the axis writes it with Full -1 unless Full is 1, so at Full 0 only
    /// the set values appear (frame.c `Dump`).
    pub(crate) fn write_parts(&self, node: &mut Node, values: &AxisValues) {
        crate::frames::frame_attrs::write_object_part(
            node,
            &self.id,
            self.ident.as_deref(),
            self.use_defs,
            true,
            &crate::keymap::assoc::AssocKeyMap::default(),
        )
        .expect("an absent associated KeyMap writes nothing");
        node.write_string(
            "Label",
            self.label.is_some(),
            true,
            self.label.as_deref().unwrap_or(&values.label),
            "Axis Label",
        );
        node.write_string(
            "Symbol",
            self.symbol.is_some(),
            true,
            self.symbol.as_deref().unwrap_or(&values.symbol),
            "Axis symbol",
        );
        let unit = self.unit.as_deref().unwrap_or(&values.unit);
        // C appends the unit's full name only when it differs from the unit
        // string (axis.c, `lab && strcmp( lab, sval )`).
        let comment = match crate::units::unit_label(unit) {
            Some(lab) if lab != unit => format!("Axis units ({lab})"),
            _ => "Axis units".to_string(),
        };
        node.write_string("Unit", self.unit.is_some(), false, unit, &comment);
        node.write_int(
            "Digits",
            self.digits.is_some(),
            false,
            i64::from(self.digits.unwrap_or(AXIS_DIGITS)),
            "Default formatting precision",
        );
        node.write_string(
            "Format",
            self.format.is_some(),
            false,
            self.format.as_deref().unwrap_or(&values.format),
            "Format specifier",
        );
        let dir = self.direction.unwrap_or(values.direction);
        node.write_int(
            "Dirn",
            self.direction.is_some(),
            false,
            i64::from(dir),
            if dir {
                "Plot in conventional direction (hint)"
            } else {
                "Plot in reverse direction (hint)"
            },
        );
        node.write_double(
            "Top",
            self.top.is_some(),
            false,
            self.top.unwrap_or(values.top),
            "Maximum legal axis value",
        );
        node.write_double(
            "Bottom",
            self.bottom.is_some(),
            false,
            self.bottom.unwrap_or(values.bottom),
            "Minimum legal axis value",
        );
    }

    /// The dump of a plain Axis object, whose unset values are the Axis
    /// class's defaults.
    pub(crate) fn to_dump_node(&self) -> Node {
        let mut node = Node::new("Axis");
        node.class_comment = Some("Coordinate axis".to_string());
        let digits = self.digits.unwrap_or(AXIS_DIGITS);
        self.write_parts(
            &mut node,
            &AxisValues {
                label: "Coordinate axis".to_string(),
                symbol: "x".to_string(),
                unit: String::new(),
                format: format!("%1.{digits}G"),
                direction: true,
                top: f64::MAX,
                bottom: -f64::MAX,
            },
        );
        node
    }

    /// Read the attributes present in an Axis node. Mirrors C's
    /// `astLoadAxis` (axis.c), which reads each with its unset default.
    pub(crate) fn read(whole: &Node) -> Self {
        // The Axis class's part of the description (astReadClassData).
        let node = &whole.section("Axis");
        let object = whole.section("Object");
        Axis {
            ident: object.get_string_if_set("Ident"),
            id: crate::object_id::ObjectId::from_object_part(&object),
            use_defs: object
                .get("UseDfs")
                .map(|_| object.get_int("UseDfs", 1) != 0),
            label: node.get_string_if_set("Label"),
            symbol: node.get_string_if_set("Symbol"),
            unit: node.get_string_if_set("Unit"),
            digits: node.get("Digits").map(|_| node.get_int("Digits", 7) as i32),
            format: node.get_string_if_set("Format"),
            direction: node.get("Dirn").map(|_| node.get_int("Dirn", 1) != 0),
            top: node.get("Top").map(|_| node.get_double("Top", f64::MAX)),
            bottom: node
                .get("Bottom")
                .map(|_| node.get_double("Bottom", -f64::MAX)),
        }
    }

    /// Apply the per-axis items of a Frame dump for axis `n` (1-based),
    /// `Lbl<n>`, `Sym<n>`, `Uni<n>`, `Dir<n>`, `Top<n>`, `Bot<n>` and
    /// `Dig<n>`, through the Axis setters, as `astLoadFrame` does after
    /// reading the Axis object (frame.c:15226). Dump writes these commented
    /// out, so only a hand-written description sets them. `Fmt<n>` is
    /// returned rather than applied, since a SkyAxis keeps its own Format.
    pub(crate) fn apply_frame_axis_keys(&mut self, node: &Node, n: usize) -> Option<String> {
        if let Some(v) = node.get_string_if_set(&format!("Lbl{n}")) {
            self.label = Some(v);
        }
        if let Some(v) = node.get_string_if_set(&format!("Sym{n}")) {
            self.symbol = Some(v);
        }
        if let Some(v) = node.get_string_if_set(&format!("Uni{n}")) {
            self.unit = Some(v);
        }
        let key = format!("Dir{n}");
        if node.get(&key).is_some() {
            self.direction = Some(node.get_int(&key, 1) != 0);
        }
        let key = format!("Top{n}");
        if node.get(&key).is_some() {
            self.top = Some(node.get_double(&key, f64::MAX));
        }
        let key = format!("Bot{n}");
        if node.get(&key).is_some() {
            self.bottom = Some(node.get_double(&key, -f64::MAX));
        }
        // SetAxisDigits keeps at least one digit (axis.c:2617).
        let key = format!("Dig{n}");
        if node.get(&key).is_some() {
            self.digits = Some((node.get_int(&key, 7) as i32).max(1));
        }
        node.get_string_if_set(&format!("Fmt{n}"))
    }

    /// Copy the attributes set on `template` onto this axis. Mirrors C's
    /// `Axis::AxisOverlay` (axis.c:1226).
    pub(crate) fn overlay_from(&mut self, template: &Axis) {
        if template.digits.is_some() {
            self.digits = template.digits;
        }
        if template.direction.is_some() {
            self.direction = template.direction;
        }
        if template.label.is_some() {
            self.label.clone_from(&template.label);
        }
        if template.symbol.is_some() {
            self.symbol.clone_from(&template.symbol);
        }
        if template.unit.is_some() {
            self.unit.clone_from(&template.unit);
        }
        if template.format.is_some() {
            self.format.clone_from(&template.format);
        }
    }
}

/// The Axis object on one axis of a plain Frame: a plain Axis, or a SkyAxis
/// that SubFrame or a loaded dump attached (frame.c:11023), as C's Frame
/// holds Axis objects of either class and dispatches to them through the
/// Axis vtab.
#[derive(Debug, Clone)]
pub(crate) enum FrameAxis {
    /// A plain Axis (axis.c).
    Plain(Axis),
    /// A SkyAxis (skyaxis.c).
    Sky(super::skyaxis::SkyAxis),
}

impl Default for FrameAxis {
    fn default() -> Self {
        FrameAxis::Plain(Axis::default())
    }
}

impl FrameAxis {
    /// The Axis-class attributes.
    pub(crate) fn axis(&self) -> &Axis {
        match self {
            FrameAxis::Plain(a) => a,
            FrameAxis::Sky(s) => &s.axis,
        }
    }

    /// The Axis-class attributes, to change.
    pub(crate) fn axis_mut(&mut self) -> &mut Axis {
        match self {
            FrameAxis::Plain(a) => a,
            FrameAxis::Sky(s) => &mut s.axis,
        }
    }

    /// The Format that has been set: the Axis one, or a SkyAxis's own
    /// (skyaxis.c `TestAxisFormat`).
    pub(crate) fn format_slot(&self) -> &Option<String> {
        match self {
            FrameAxis::Plain(a) => &a.format,
            FrameAxis::Sky(s) => &s.format,
        }
    }

    /// The Format that has been set, to change.
    pub(crate) fn format_slot_mut(&mut self) -> &mut Option<String> {
        match self {
            FrameAxis::Plain(a) => &mut a.format,
            FrameAxis::Sky(s) => &mut s.format,
        }
    }

    /// The Digits used for the axis: its own, else the Frame's.
    pub(crate) fn digits_value(&self, frame_digits: i32) -> i32 {
        self.axis().digits.unwrap_or(frame_digits)
    }

    /// `astGetAxisFormat` with the Frame's Digits lent: axis.c
    /// `GetDefaultFormat` (`"%1.<Digits>G"`) or skyaxis.c `GetAxisFormat`.
    pub(crate) fn format_value(&self, frame_digits: i32) -> String {
        match self {
            FrameAxis::Plain(a) => a
                .format
                .clone()
                .unwrap_or_else(|| format!("%1.{}G", self.digits_value(frame_digits))),
            FrameAxis::Sky(s) => s.format_value(frame_digits),
        }
    }

    /// `astGetAxisUnit`: blank unless set, or the SkyAxis one.
    pub(crate) fn unit_value(&self, frame_digits: i32) -> String {
        match self {
            FrameAxis::Plain(a) => a.unit.clone().unwrap_or_default(),
            FrameAxis::Sky(s) => s.unit_value(frame_digits),
        }
    }

    /// `astGetAxisNormUnit`, or `None` for a plain Axis, whose NormUnit the
    /// Frame derives from the Unit it reports (frame.c:13149).
    pub(crate) fn sky_norm_unit(&self, frame_digits: i32) -> Option<String> {
        match self {
            FrameAxis::Plain(_) => None,
            FrameAxis::Sky(s) => Some(s.norm_unit_value(frame_digits)),
        }
    }

    /// `astGetAxisDirection`.
    pub(crate) fn direction_value(&self) -> bool {
        match self {
            FrameAxis::Plain(a) => a.direction.unwrap_or(true),
            FrameAxis::Sky(s) => s.direction_value(),
        }
    }

    /// `astGetAxisTop`.
    pub(crate) fn top_value(&self) -> f64 {
        match self {
            FrameAxis::Plain(a) => a.top.unwrap_or(f64::MAX),
            FrameAxis::Sky(s) => s.top_value(),
        }
    }

    /// `astGetAxisBottom`.
    pub(crate) fn bottom_value(&self) -> f64 {
        match self {
            FrameAxis::Plain(a) => a.bottom.unwrap_or(-f64::MAX),
            FrameAxis::Sky(s) => s.bottom_value(),
        }
    }

    /// `astAxisGap` on this Axis object, with its own Format and Digits.
    // C: axis.c `AxisGap`, or skyaxis.c `AxisGap`, which reads the SkyAxis's
    // own Format (`GetAxisFormat`) and Digits (`astGetAxisDigits`), both
    // defaulting without anything lent by a Frame.
    pub(crate) fn axis_gap(&self, gap: f64) -> AstResult<(f64, Option<i32>)> {
        match self {
            FrameAxis::Plain(_) => plain_axis_gap(gap),
            FrameAxis::Sky(s) => super::skyaxis::sky_axis_gap(
                &s.format_value(AXIS_DIGITS),
                s.digits_value(AXIS_DIGITS),
                gap,
            ),
        }
    }

    /// `astAxisAbbrev` on this Axis object.
    pub(crate) fn axis_abbrev(
        &self,
        fmt: &str,
        str1: Option<&str>,
        str2: &str,
    ) -> crate::error::AstResult<usize> {
        match self {
            FrameAxis::Plain(_) => Ok(plain_axis_abbrev(str1, str2)),
            FrameAxis::Sky(s) => {
                super::skyaxis::sky_axis_abbrev(fmt, s.digits_value(AXIS_DIGITS), str1, str2)
            }
        }
    }

    /// The minus signs in `text`, a value this Axis object formatted with
    /// `fmt`; see [`Frame::minus_signs`](super::Frame::minus_signs).
    pub(crate) fn axis_minus_signs(&self, fmt: &str, text: &str) -> Vec<usize> {
        match self {
            FrameAxis::Plain(_) => super::axis_format::plain_minus_signs(fmt, text),
            FrameAxis::Sky(s) => {
                super::skyaxis::sky_minus_signs(fmt, s.digits_value(AXIS_DIGITS), text)
            }
        }
    }

    /// `astAxisFields` on this Axis object.
    pub(crate) fn axis_fields(
        &self,
        fmt: &str,
        text: &str,
        maxfld: usize,
    ) -> crate::error::AstResult<super::FieldSplit> {
        match self {
            FrameAxis::Plain(_) => plain_axis_fields(fmt, text, maxfld),
            FrameAxis::Sky(s) => {
                super::skyaxis::sky_axis_fields(fmt, s.digits_value(AXIS_DIGITS), text, maxfld)
            }
        }
    }

    /// The kind of Axis, as `Frame::get_axis` reports it.
    pub(crate) fn kind(&self) -> super::AxisKind {
        match self {
            FrameAxis::Plain(_) => super::AxisKind::Plain,
            FrameAxis::Sky(s) => s.kind(),
        }
    }

    /// The Axis object's dump: axis.c `Dump`, or skyaxis.c `Dump`.
    pub(crate) fn to_dump_node(&self) -> Node {
        match self {
            FrameAxis::Plain(a) => a.to_dump_node(),
            FrameAxis::Sky(s) => s.to_node_dump(),
        }
    }

    /// Read an Axis object of either class from a dump.
    pub(crate) fn read(node: &Node) -> crate::error::AstResult<Self> {
        use crate::serial::Serializable;
        Ok(if node.class == "SkyAxis" {
            FrameAxis::Sky(super::skyaxis::SkyAxis::from_node(node)?)
        } else {
            FrameAxis::Plain(Axis::read(node))
        })
    }

    /// Apply the per-axis items of a Frame dump for axis `n` (1-based),
    /// the Format going to a SkyAxis's own Format.
    /// See [`Axis::apply_frame_axis_keys`].
    pub(crate) fn apply_frame_axis_keys(&mut self, node: &Node, n: usize) {
        if let Some(f) = self.axis_mut().apply_frame_axis_keys(node, n) {
            *self.format_slot_mut() = Some(f);
        }
    }

    /// Overlay the attributes set on the template Axis object. Mirrors
    /// `astAxisOverlay`, dispatched on the template's class: axis.c:1226 for
    /// the Axis attributes, then, for a SkyAxis onto a SkyAxis,
    /// skyaxis.c:1370 for its Format, AsTime, IsLatitude and Centerzero.
    pub(crate) fn overlay_from(&mut self, template: &FrameAxis) {
        self.axis_mut().overlay_from(template.axis());
        if let (FrameAxis::Sky(r), FrameAxis::Sky(t)) = (self, template) {
            if t.format.is_some() {
                r.format.clone_from(&t.format);
            }
            if t.as_time.is_some() {
                r.as_time = t.as_time;
            }
            if t.is_latitude.is_some() {
                r.is_latitude = t.is_latitude;
            }
            if t.centre_zero.is_some() {
                r.centre_zero = t.centre_zero;
            }
        }
    }
}

/// Whether `val` lies between `lo` and `hi`, including the limits when
/// `closed`. Mirrors axis.c `AxisIn`.
pub(crate) fn axis_in(lo: f64, hi: f64, val: f64, closed: bool) -> bool {
    if closed {
        lo <= val && val <= hi
    } else {
        lo < val && val < hi
    }
}

/// C's `sscanf( s, "%lg%n", ... )`: skip leading white space, then read a
/// floating constant as `strtod` does. Returns the value and the number of
/// bytes consumed, white space included.
fn scan_lg(s: &[u8]) -> Option<(f64, usize)> {
    let ws = s
        .iter()
        .take_while(|&&b| super::axis_format::is_c_space(b))
        .count();
    super::axis_format::c_strtod(&s[ws..]).map(|(v, n)| (v, ws + n))
}

/// A "nice" gap size close to `gap` for a plain axis, and the number of
/// minor divisions to draw within it.
/// The minor count is `None` when `gap` is zero, where C leaves it unchanged.
///
/// # Errors
///
/// - `ErrorCode::Bdpar` when `gap` is not finite, or so small that its
///   power of ten underflows to zero.
// C: axis.c `AxisGap` (axis.c:915). A bad gap is not tested for, so
// BAD_VALUE (-DBL_MAX) gives -infinity, as in C. For the inputs the error
// covers C converts a NaN or infinite ratio to `int`, which is undefined.
pub(crate) fn plain_axis_gap(gap: f64) -> AstResult<(f64, Option<i32>)> {
    const TABLE1: [f64; 10] = [1.0, 2.0, 2.0, 5.0, 5.0, 5.0, 5.0, 10.0, 10.0, 10.0];
    const TABLE2: [i32; 10] = [5, 4, 4, 5, 5, 5, 5, 5, 5, 5];
    if gap == 0.0 {
        return Ok((0.0, None));
    }
    let positive = gap >= 0.0;
    let absgap = if positive { gap } else { -gap };
    let b = crate::math::powf(10.0, crate::math::log10(absgap).floor());
    if !gap.is_finite() || b == 0.0 {
        return Err(AstError::new(
            ErrorCode::Bdpar,
            format!("astGap: no nice gap can be found close to {gap}."),
        ));
    }
    let index = ((absgap / b).round() as i32 - 1) as usize;
    let result = b * TABLE1[index];
    Ok((if positive { result } else { -result }, Some(TABLE2[index])))
}

/// A "nice" axis value close to `value`: an integral number of gaps from
/// the origin, so the origin falls on a major tick.
/// Zero if `gap` is zero or bad, or `value` is bad.
// C: axis.c `AxisCentre` (axis.c:853).
pub(crate) fn plain_axis_centre(value: f64, gap: f64) -> f64 {
    use crate::mappings::helpers::is_bad;
    if gap != 0.0 && !is_bad(gap) && !is_bad(value) {
        gap * (0.5 + value / gap).floor()
    } else {
        0.0
    }
}

/// The byte offset into `str2` of the text that differs from `str1`, for a
/// plain axis, whose formatted values have a single field: zero, unless
/// the strings are identical, when it is the length of `str2`. With no
/// `str1` it is zero, the start of the only field.
// C: axis.c `AxisAbbrev` (axis.c:273).
pub(crate) fn plain_axis_abbrev(str1: Option<&str>, str2: &str) -> usize {
    if str1 == Some(str2) { str2.len() } else { 0 }
}

/// Split a value formatted with `fmt` on a plain axis into its fields, up
/// to `maxfld` of them.
/// A decimal value is one field.
/// A value in log form (`fmt` with the `&` flag) is two, `10` and the
/// exponent, except that zero, never written as a power, is one.
// C: axis.c `AxisFields` (axis.c:414). Only the `log` flag of the parsed
// Format is used, so the Digits handed to `ParseAxisFormat` do not matter.
// The log delimiter depends on whether escape sequences are on.
pub(crate) fn plain_axis_fields(
    fmt: &str,
    text: &str,
    maxfld: usize,
) -> crate::error::AstResult<super::FieldSplit> {
    use crate::constants::BAD_VALUE;
    let mut out = super::FieldSplit {
        fields: Vec::new(),
        value: BAD_VALUE,
    };
    let parsed = super::axis_format::parse_axis_format(fmt, AXIS_DIGITS)?;
    let s = text.as_bytes();
    if parsed.log {
        if maxfld <= 1 {
            return Ok(out);
        }
        let start = s.iter().take_while(|&&b| b == b' ').count();
        let mut p = start;
        let neg = s.get(p) == Some(&b'-');
        if neg || s.get(p) == Some(&b'+') {
            p += 1;
        }
        let del = if crate::escapes::escapes() {
            crate::escapes::EXDEL.as_bytes()
        } else {
            super::axis_format::LOG_TXT.as_bytes()
        };
        if s[p..].starts_with(del) {
            // C counts two characters past the sign, the "10", whatever the
            // delimiter's length.
            let nc0 = p + 2 - start;
            p += del.len();
            if let Some((value, n)) = scan_lg(&s[p..]) {
                out.fields = vec![start..start + nc0, p..p + n];
                let v = crate::math::powf(10.0, value);
                out.value = if neg { -v } else { v };
            } else if s[p..].starts_with(b"<bad>") {
                out.fields = vec![start..start + nc0, p..p + 5];
                out.value = 0.0;
            }
        } else if let Some((value, n)) = scan_lg(&s[p..]) {
            if value == 0.0 {
                out.fields = std::iter::once(start..p + n).collect();
                out.value = 0.0;
            }
        }
    } else if let Some((value, n)) = scan_lg(s) {
        // `"%lg %n"`: the space before `%n` also consumes trailing white
        // space, and the whole string must be read.
        let n = n + s[n..]
            .iter()
            .take_while(|&&b| super::axis_format::is_c_space(b))
            .count();
        if n >= s.len() && maxfld > 0 {
            let start = s.iter().take_while(|&&b| b == b' ').count();
            let mut end = s.len();
            while end > 0 && s[end - 1] == b' ' {
                end -= 1;
            }
            out.fields = std::iter::once(start..end).collect();
            out.value = value;
        }
    }
    Ok(out)
}
