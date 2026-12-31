// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Objects in their JavaScript roles, Native text, and the constructors.
//!
//! JavaScript has three classes of object: FrameSet, Frame and Mapping.
//! [`wrap`] gives an object the role its class plays, and refuses the classes
//! this release has no wrapper for. Every argument object is borrowed and
//! copied, so an object passed to a constructor is left as it was.

use ndarray::Array2;
use starlink_ast::attributes::Attributes;
use starlink_ast::classes::{class_is_a, frame_class_name, mapping_class_name};
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::frames::{
    BasicFrameBuilder, CmpFrame, DSBSpecFrame, FluxFrame, Frame, FrameSet, SkyFrame, SpecFluxFrame,
    SpecFrame, SpectralFrame, TimeFrame,
};
use starlink_ast::mappings::{
    CmpMap, Composition, LutMap, Mapping, MatrixMap, PermMap, ShiftMap, UnitMap, WinMap, ZoomMap,
};
use starlink_ast::plot::Plot;
use starlink_ast::plot3d::Plot3D;
use starlink_ast::{AnyObject, Channel, NativeChannel};

use crate::fault::{Fault, Outcome};
use crate::whole::{to_i64s, to_usize, to_usizes};

/// An object in the role JavaScript gives it.
#[derive(Debug)]
pub enum Wrapped {
    /// A FrameSet, which is both a Frame and a Mapping.
    FrameSet(Box<FrameSet>),
    /// A Plot, a FrameSet that draws.
    Plot(Box<Plot>),
    /// A Plot3D, a FrameSet that draws in three dimensions.
    Plot3D(Box<Plot3D>),
    /// Any other Frame.
    Frame(Box<dyn Frame>),
    /// Any other Mapping.
    Mapping(Box<dyn Mapping>),
}

fn unsupported(class: &str) -> Fault {
    Fault::Unsupported(format!("{class} objects are not supported in this release"))
}

/// The wrapper for an object a Channel read returned.
///
/// A Region and anything that is neither a Frame nor a Mapping (a KeyMap, a
/// Table, a Channel) is a [`Fault::Unsupported`] naming its class.
pub fn wrap(object: AnyObject) -> Outcome<Wrapped> {
    let object = match object {
        AnyObject::FrameSet(frameset) => return Ok(Wrapped::FrameSet(Box::new(frameset))),
        AnyObject::Plot(plot) => return Ok(Wrapped::Plot(plot)),
        AnyObject::Plot3D(plot3d) => return Ok(Wrapped::Plot3D(plot3d)),
        other => other,
    };
    let class = object.class_name();
    // A Region is a Frame and a Mapping, so it is refused before either test.
    if object.as_region().is_some() {
        return Err(unsupported(class));
    }
    if object.as_frame().is_some() {
        return object
            .into_frame()
            .map(Wrapped::Frame)
            .ok_or_else(|| unsupported(class));
    }
    object
        .into_mapping()
        .map(Wrapped::Mapping)
        .ok_or_else(|| unsupported(class))
}

/// The object a Native text holds, in its role.
pub fn from_native(text: &str) -> Outcome<Wrapped> {
    wrap(starlink_ast::from_native_string(text)?)
}

/// `frame` as an [`AnyObject`], for writing; a class the library cannot write
/// is a [`Fault::Unsupported`].
pub fn frame_to_any(frame: &dyn Frame) -> Outcome<AnyObject> {
    AnyObject::from_frame(frame).ok_or_else(|| unsupported(frame_class_name(frame)))
}

/// `mapping` as an [`AnyObject`], for writing; a class the library cannot
/// write is a [`Fault::Unsupported`].
pub fn mapping_to_any(mapping: &dyn Mapping) -> Outcome<AnyObject> {
    AnyObject::from_mapping(mapping).ok_or_else(|| unsupported(mapping_class_name(mapping)))
}

/// The Native text a NativeChannel writes for `object`, with its `Comment`
/// and `Full` set where they are given and left at the channel's defaults
/// where they are not.
pub fn to_native(object: &AnyObject, comment: Option<bool>, full: Option<i32>) -> Outcome<String> {
    let mut channel = NativeChannel::with_string_sink();
    if let Some(comment) = comment {
        channel.config_mut().set_comment(comment);
    }
    if let Some(full) = full {
        channel.config_mut().set_full(full.into());
    }
    channel.write(object)?;
    Ok(channel.into_string())
}

/// Whether `class` is `name` or descends from it; a `name` that is no AST
/// class, as C spells the names, is a [`Fault::Range`].
pub fn is_a(class: &'static str, name: &str) -> Outcome<bool> {
    class_is_a(class, name).ok_or_else(|| {
        Fault::Range(format!(
            "\"{name}\" is not the name of an AST class (names are matched as C spells them)"
        ))
    })
}

/// A value JavaScript gives `setAttr`.
#[derive(Clone, Copy, Debug)]
pub enum AttrValue<'a> {
    /// A string, used as it is.
    Text(&'a str),
    /// A number, written as JavaScript prints it.
    Number(f64),
    /// A boolean, written as `1` or `0`.
    Bool(bool),
}

/// The text `setAttr` gives an attribute for `value`.
pub fn attr_text(value: AttrValue<'_>) -> String {
    match value {
        AttrValue::Text(text) => text.to_string(),
        AttrValue::Number(x) => javascript_number(x),
        AttrValue::Bool(b) => u8::from(b).to_string(),
    }
}

/// `setAttr(name, value)` on `target`: one assignment, whatever the value's
/// text holds, so a comma followed by `name=` does not start another.
pub fn set_attr<T: Attributes + ?Sized>(
    target: &mut T,
    name: &str,
    value: AttrValue<'_>,
) -> Outcome<()> {
    Ok(target.set_attribute(name, &attr_text(value))?)
}

/// `x` as JavaScript's `String(x)` writes it.
///
/// The digits are the shortest that read back as `x` ([`shortest_digits`]),
/// laid out as ECMAScript's `Number::toString` lays them out: in fixed
/// notation from 1e-6 up to 1e21, and as `d.ddde+n` or `d.ddde-n` outside it.
pub(crate) fn javascript_number(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if x == 0.0 {
        return "0".to_string();
    }
    let (digits, exponent) = shortest_digits(x.abs());
    let k = digits.len() as i32;
    // The value is 0.<digits> times 10 to the n.
    let n = exponent + 1;
    let text = if k <= n && n <= 21 {
        digits + &"0".repeat((n - k) as usize)
    } else if 0 < n && n <= 21 {
        let (whole, fraction) = digits.split_at(n as usize);
        format!("{whole}.{fraction}")
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat(-n as usize))
    } else {
        let e = n - 1;
        let sign = if e < 0 { '-' } else { '+' };
        let (first, rest) = digits.split_at(1);
        if rest.is_empty() {
            format!("{first}e{sign}{}", e.abs())
        } else {
            format!("{first}.{rest}e{sign}{}", e.abs())
        }
    };
    if x < 0.0 { format!("-{text}") } else { text }
}

/// The digits and exponent of `{:e}` applied to `x`.
fn scientific(x: f64, precision: Option<usize>) -> (String, i32) {
    let text = match precision {
        Some(p) => format!("{x:.p$e}"),
        None => format!("{x:e}"),
    };
    let (mantissa, exponent) = text.split_once('e').expect("`{:e}` writes an exponent");
    let digits = mantissa.chars().filter(|&c| c != '.').collect();
    let exponent = exponent.parse().expect("`{:e}` writes a whole exponent");
    (digits, exponent)
}

/// The shortest digits that read back as `x`, a positive finite number,
/// and the exponent of the first: `x` is `d.ddd` times 10 to it.
///
/// Where two candidates of that length are equally close to `x`, ECMAScript
/// takes the one whose last digit is even, and Rust's `{:e}` does not always:
/// it writes 2^-25 as `2.9802322387695313e-8`, where JavaScript writes
/// `2.9802322387695312e-8`. A tie is found from the exact decimal expansion
/// of `x`, which never runs past 767 significant digits.
fn shortest_digits(x: f64) -> (String, i32) {
    let (digits, exponent) = scientific(x, None);
    let k = digits.len();
    let (exact, exact_exponent) = scientific(x, Some(800));
    if exact_exponent != exponent {
        // The shortest digits rounded up to a power of ten, whose last digit
        // is already even.
        return (digits, exponent);
    }
    let (lower, rest) = exact.split_at(k);
    let tie = rest.starts_with('5') && rest[1..].bytes().all(|b| b == b'0');
    if !tie {
        return (digits, exponent);
    }
    let even = if lower.ends_with(['0', '2', '4', '6', '8']) {
        lower.to_string()
    } else {
        increment(lower)
    };
    // The candidate must still read back as x; the carry of an increment
    // can lengthen it by a digit, which moves its exponent up by one.
    let even_exponent = exponent + (even.len() - k) as i32;
    let reread: f64 = format!("{}.{}e{even_exponent}", &even[..1], &even[1..])
        .parse()
        .expect("the digits form a number");
    if even == digits || reread != x {
        return (digits, exponent);
    }
    (even.trim_end_matches('0').to_string(), even_exponent)
}

/// `digits` plus one in the last place.
fn increment(digits: &str) -> String {
    let mut bytes = digits.as_bytes().to_vec();
    for b in bytes.iter_mut().rev() {
        if *b == b'9' {
            *b = b'0';
        } else {
            *b += 1;
            return String::from_utf8(bytes).expect("ASCII digits");
        }
    }
    format!("1{}", String::from_utf8(bytes).expect("ASCII digits"))
}

/// `frame` boxed, after applying `options` as the C constructors apply
/// theirs.
fn configured<F: Frame + 'static>(mut frame: F, options: &str) -> Outcome<Box<dyn Frame>> {
    if !options.is_empty() {
        frame.set_attributes(options)?;
    }
    Ok(Box::new(frame))
}

/// A Frame of `naxes` axes.
pub fn new_frame(naxes: f64, options: &str) -> Outcome<Box<dyn Frame>> {
    let naxes = to_usize(naxes, "naxes")?;
    configured(BasicFrameBuilder::new(naxes).build()?, options)
}

/// A SkyFrame, its System unset until `options` sets it.
pub fn sky_frame(options: &str) -> Outcome<Box<dyn Frame>> {
    configured(SkyFrame::unset_system(), options)
}

/// A SpecFrame, its System unset until `options` sets it.
pub fn spec_frame(options: &str) -> Outcome<Box<dyn Frame>> {
    configured(SpecFrame::unset_system(), options)
}

/// The fault of giving `frame` for the constructor's parameter `param`, which
/// takes a `class`.
fn wrong_class(frame: &dyn Frame, param: &str, class: &str) -> Fault {
    Fault::Type(format!(
        "{param} must be a {class}, not a {}",
        frame_class_name(frame)
    ))
}

/// A copy of `frame`, given for the constructor's parameter `param`, as the
/// SpecFrame or DSBSpecFrame it must be.
fn spectral_frame(frame: &dyn Frame, param: &str) -> Outcome<SpectralFrame> {
    let any = frame.as_any();
    if let Some(dsb) = any.downcast_ref::<DSBSpecFrame>() {
        return Ok(dsb.clone().into());
    }
    any.downcast_ref::<SpecFrame>()
        .map(|spec| spec.clone().into())
        .ok_or_else(|| wrong_class(frame, param, "SpecFrame"))
}

/// A DSBSpecFrame, its System unset until `options` sets it.
pub fn dsb_spec_frame(options: &str) -> Outcome<Box<dyn Frame>> {
    configured(DSBSpecFrame::unset_system(), options)
}

/// A FluxFrame for fluxes measured at `spec_val`, a position in the
/// SpecFrame or DSBSpecFrame `spec_frame`; with no `spec_val`, or a NaN, the
/// position is unknown.
pub fn flux_frame(
    spec_val: Option<f64>,
    spec_frame: Option<&dyn Frame>,
    options: &str,
) -> Outcome<Box<dyn Frame>> {
    let spec_val = spec_val.filter(|v| !v.is_nan()).unwrap_or(BAD_VALUE);
    let mut flux = FluxFrame::with_spec_val(spec_val, None);
    if let Some(frame) = spec_frame {
        flux.set_spec_frame(spectral_frame(frame, "specFrame")?);
    }
    configured(flux, options)
}

/// A SpecFluxFrame of copies of the SpecFrame or DSBSpecFrame `spec` and the
/// FluxFrame `flux`.
pub fn spec_flux_frame(
    spec: &dyn Frame,
    flux: &dyn Frame,
    options: &str,
) -> Outcome<Box<dyn Frame>> {
    let spec = spectral_frame(spec, "spec")?;
    let flux = flux
        .as_any()
        .downcast_ref::<FluxFrame>()
        .ok_or_else(|| wrong_class(flux, "flux", "FluxFrame"))?;
    configured(SpecFluxFrame::new(spec, flux.clone()), options)
}

/// A TimeFrame, its System unset until `options` sets it.
pub fn time_frame(options: &str) -> Outcome<Box<dyn Frame>> {
    configured(TimeFrame::unset_system(), options)
}

/// A CmpFrame of copies of `a` and `b`.
pub fn cmp_frame(a: &dyn Frame, b: &dyn Frame, options: &str) -> Outcome<Box<dyn Frame>> {
    configured(CmpFrame::new(a.snapshot(), b.snapshot())?, options)
}

/// A FrameSet holding `frame` alone, with `options` applied, as C's
/// constructor applies them.
pub fn frame_set(frame: Box<dyn Frame>, options: &str) -> Outcome<FrameSet> {
    let mut frameset = FrameSet::new(frame);
    if !options.is_empty() {
        frameset.set_attributes(options)?;
    }
    Ok(frameset)
}

/// A UnitMap of `ncoord` coordinates.
pub fn unit_map(ncoord: f64) -> Outcome<Box<dyn Mapping>> {
    let ncoord = to_usize(ncoord, "ncoord")?;
    Ok(Box::new(UnitMap::new(ncoord)?))
}

/// A ShiftMap adding `shifts`.
pub fn shift_map(shifts: &[f64]) -> Outcome<Box<dyn Mapping>> {
    Ok(Box::new(ShiftMap::new(shifts.to_vec())?))
}

/// A ZoomMap of `ncoord` coordinates multiplying by `factor`.
pub fn zoom_map(ncoord: f64, factor: f64) -> Outcome<Box<dyn Mapping>> {
    let ncoord = to_usize(ncoord, "ncoord")?;
    Ok(Box::new(ZoomMap::new(ncoord, factor)?))
}

/// A WinMap taking the window with corners `ina` and `inb` to the one with
/// corners `outa` and `outb`.
pub fn win_map(ina: &[f64], inb: &[f64], outa: &[f64], outb: &[f64]) -> Outcome<Box<dyn Mapping>> {
    Ok(Box::new(WinMap::from_corners(ina, inb, outa, outb)?))
}

/// A MatrixMap of `nout` rows of `nin` elements, given row by row.
///
/// Any other number of elements is a [`Fault::Range`].
pub fn matrix_map(nin: f64, nout: f64, elements: &[f64]) -> Outcome<Box<dyn Mapping>> {
    let nin = to_usize(nin, "nin")?;
    let nout = to_usize(nout, "nout")?;
    if nin.checked_mul(nout) != Some(elements.len()) {
        return Err(Fault::Range(format!(
            "{} matrix elements were given, where {nout} rows of {nin} were wanted",
            elements.len()
        )));
    }
    let matrix = Array2::from_shape_vec((nout, nin), elements.to_vec())
        .expect("the length was checked against the shape");
    Ok(Box::new(MatrixMap::new(matrix)?))
}

/// A square MatrixMap with `diag` on its diagonal.
pub fn diagonal_map(diag: &[f64]) -> Outcome<Box<dyn Mapping>> {
    Ok(Box::new(MatrixMap::diagonal(diag.len(), diag.len(), diag)?))
}

/// A PermMap; `inperm` and `outperm` follow the library's rules unchanged.
pub fn perm_map(inperm: &[f64], outperm: &[f64], constants: &[f64]) -> Outcome<Box<dyn Mapping>> {
    let inperm = to_i64s(inperm, "inperm")?;
    let outperm = to_i64s(outperm, "outperm")?;
    Ok(Box::new(PermMap::new(&inperm, &outperm, constants)?))
}

/// A LutMap of the values `lut`, the first at `start` and the rest `inc`
/// apart.
pub fn lut_map(lut: &[f64], start: f64, inc: f64) -> Outcome<Box<dyn Mapping>> {
    Ok(Box::new(LutMap::new(lut, start, inc)?))
}

/// `a` followed by `b`, of copies of both.
pub fn series(a: &dyn Mapping, b: &dyn Mapping) -> Outcome<Box<dyn Mapping>> {
    Ok(Box::new(CmpMap::new(
        a.clone_box(),
        b.clone_box(),
        Composition::Series,
    )?))
}

/// `a` beside `b`, of copies of both.
pub fn parallel(a: &dyn Mapping, b: &dyn Mapping) -> Outcome<Box<dyn Mapping>> {
    Ok(Box::new(CmpMap::new(
        a.clone_box(),
        b.clone_box(),
        Composition::Parallel,
    )?))
}

/// The outputs (1-based) that some inputs of a Mapping alone decide, and the
/// Mapping from those inputs to those outputs.
pub type Split = (Vec<usize>, Box<dyn Mapping>);

/// The outputs that `in_axes` (1-based) of `mapping` alone decide, and the
/// Mapping from those inputs to those outputs, or `None` if they do not
/// split off.
pub fn map_split(mapping: &dyn Mapping, in_axes: &[f64]) -> Outcome<Option<Split>> {
    Ok(mapping.map_split(&to_usizes(in_axes, "inAxes")?)?)
}

/// A Frame of `axes` (1-based) of `frame`, and the Mapping from `frame` to it.
pub fn pick_axes(frame: &dyn Frame, axes: &[f64]) -> Outcome<(Box<dyn Frame>, Box<dyn Mapping>)> {
    Ok(starlink_ast::frames::pick_axes(
        frame,
        &to_usizes(axes, "axes")?,
    )?)
}
