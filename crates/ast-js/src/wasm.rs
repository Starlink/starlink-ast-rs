// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The WebAssembly wrappers: the five classes and the module functions of the
//! JavaScript package.
//!
//! Each body converts its arguments, makes one call into the plain-Rust layer
//! or the library, and converts the result. Every object argument is borrowed
//! as JavaScript holds it and copied through a hidden method (`__asFrame`,
//! `__asMapping`, `__copy`), so no exported class is ever a by-value
//! parameter, which wasm-bindgen would move out of the caller's object.
//! Integers a caller gives cross as `f64` and are checked by
//! [`whole`](crate::whole), since wasm-bindgen truncates and wraps integer
//! parameters.

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{
    Array, BigInt, BigInt64Array, Error, Float32Array, Float64Array, Function, Int16Array,
    Int32Array, JsString, Object, RangeError, Reflect, TypeError, Uint8Array,
};
use starlink_ast::attributes::Attributes;
use starlink_ast::classes::{frame_class_name, mapping_class_name};
use starlink_ast::constants::PACKAGE_STRING;
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::fitschan::TableSource;
use starlink_ast::fitstable::{ColumnData, FitsTable as AstFitsTable};
use starlink_ast::frames::{Frame as AstFrame, FrameRef, FrameSearch, FrameSet as AstFrameSet};
use starlink_ast::mappings::Mapping as AstMapping;
use starlink_ast::{Channel, FitsChan as AstFitsChan};
use wasm_bindgen::convert::TryFromJsValue;
use wasm_bindgen::prelude::*;

use crate::fault::Fault;
use crate::frameset::{FrameSetOps, Which};
use crate::objects::{AttrValue, Wrapped};
use crate::{fits, frameset, objects, points, whole};

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &'static str = r#"
/** A Frame, or a FrameSet, Plot or Plot3D acting as its current Frame. */
export type FrameLike = Frame | FrameSet | Plot | Plot3D;
/** A Mapping, or a FrameSet, Plot or Plot3D acting as its base-to-current Mapping. */
export type MappingLike = Mapping | FrameSet | Plot | Plot3D;
/** A Frame of a FrameSet: its index, from 1, or its base or current Frame. */
export type FrameRef = number | "base" | "current";
/** The type of a FitsTable column. */
export type ColumnType = "byte" | "short" | "int" | "long" | "float" | "double" | "string";
/** The values of a FitsTable column, every row in order. */
export type ColumnData =
  | Float64Array
  | Float32Array
  | Int32Array
  | Int16Array
  | Uint8Array
  | BigInt64Array
  | string[];
/** The settings of the Native channel `toNative` writes through. */
export interface NativeOptions {
  /** Whether comments are written; true unless given. */
  comment?: boolean;
  /** How much is written: -1 the least, 0 (the default) the usual, 1 everything. */
  full?: -1 | 0 | 1;
}
/** What `unformat` read: the value, and how many characters it used. */
export interface Unformatted {
  value: number;
  nchars: number;
}
/** The point `offset2` reached, and the direction of the geodesic there. */
export interface Offset2 {
  point: number[];
  angle: number;
}
/** The point `resolve` found, and the two distances. */
export interface Resolved {
  point: number[];
  d1: number;
  d2: number;
}
/** The Frame of the axes `pickAxes` picked, and the Mapping to it. */
export interface PickedAxes {
  frame: Frame;
  map: Mapping;
}
/** The outputs `mapSplit` found, from 1, and the Mapping to them. */
export interface Split {
  outAxes: number[];
  map: Mapping;
}
/**
 * A function a FitsChan calls during `read` for the table a `-TAB` axis
 * needs. It must return synchronously and must not use the FitsChan being
 * read.
 */
export type TableSource = (
  extname: string,
  extver: number,
  extlevel: number,
) => FitsTable | null | undefined;
"#;

// ------------------------------------------------------------------------
// Errors
// ------------------------------------------------------------------------

thread_local! {
    /// The class AST errors are thrown as, which the package's TypeScript
    /// registers when it initializes the module.
    static ERROR_CLASS: RefCell<Option<Function>> = const { RefCell::new(None) };
}

/// Registers the class an AST error is thrown as. Called once by `init`.
#[wasm_bindgen(js_name = "__setErrorClass")]
pub fn set_error_class(ctor: Function) {
    ERROR_CLASS.with(|class| *class.borrow_mut() = Some(ctor));
}

/// The registered error class constructed with the error's code, status and
/// messages: the message, then each piece of context in the order added.
fn ast_error(error: &AstError) -> JsValue {
    let messages: Array = std::iter::once(error.message())
        .chain(error.context().iter().map(String::as_str))
        .map(JsValue::from_str)
        .collect();
    let code = error.code();
    match ERROR_CLASS.with(|class| class.borrow().clone()) {
        Some(class) => Reflect::construct(
            &class,
            &Array::of3(
                &JsValue::from_str(code.c_name()),
                &JsValue::from(code.as_raw()),
                &messages,
            ),
        )
        .unwrap_or_else(|thrown| thrown),
        None => Error::new(&String::from(messages.join("\n"))).into(),
    }
}

/// The JavaScript exception for `fault`.
fn throw(fault: Fault) -> JsValue {
    match fault {
        Fault::Ast(error) => ast_error(&error),
        Fault::Range(message) => RangeError::new(&message).into(),
        Fault::Type(message) => TypeError::new(&message).into(),
        Fault::Unsupported(message) => Error::new(&message).into(),
    }
}

impl From<Fault> for JsValue {
    fn from(fault: Fault) -> Self {
        throw(fault)
    }
}

/// A library result, its error thrown as an `AstError`.
fn lib<T>(result: AstResult<T>) -> Result<T, JsValue> {
    result.map_err(|error| throw(Fault::Ast(error)))
}

fn type_error(message: String) -> JsValue {
    TypeError::new(&message).into()
}

// ------------------------------------------------------------------------
// Argument and result conversions
// ------------------------------------------------------------------------

fn options(options: &Option<String>) -> &str {
    options.as_deref().unwrap_or("")
}

/// Whether `value` is an object with a method `name`.
fn has_method(value: &JsValue, name: &str) -> bool {
    value.is_object()
        && Reflect::get(value, &JsValue::from_str(name)).is_ok_and(|method| method.is_function())
}

/// Whether `value` is an object its holder has freed, as the TypeScript
/// layer's hidden `__freed` property records it.
fn is_freed(value: &JsValue) -> bool {
    Reflect::get(value, &JsValue::from_str("__freed")).is_ok_and(|freed| freed.is_truthy())
}

/// The copy `value`'s hidden method `method` returns, as a `T`; `param` is
/// the parameter's name and `wanted` what it takes, for the `TypeError` a
/// value of any other kind, or a freed object, is.
fn copy_arg<T: TryFromJsValue>(
    value: &JsValue,
    method: &str,
    param: &str,
    wanted: &str,
) -> Result<T, JsValue> {
    let wrong = || type_error(format!("{param} must be {wanted}"));
    if !has_method(value, method) {
        return Err(wrong());
    }
    if is_freed(value) {
        return Err(type_error(format!("{param} has been freed")));
    }
    let copy: Function = Reflect::get(value, &JsValue::from_str(method))?.into();
    T::try_from_js_value(copy.call0(value)?).map_err(|_| wrong())
}

/// A copy of the Frame, FrameSet, Plot or Plot3D `value` holds.
fn frame_arg(value: &JsValue, param: &str) -> Result<Box<dyn AstFrame>, JsValue> {
    copy_arg::<Frame>(
        value,
        "__asFrame",
        param,
        "a Frame, FrameSet, Plot or Plot3D",
    )
    .map(|f| f.inner)
}

/// A copy of the Mapping, FrameSet, Plot or Plot3D `value` holds.
fn mapping_arg(value: &JsValue, param: &str) -> Result<Box<dyn AstMapping>, JsValue> {
    copy_arg::<Mapping>(
        value,
        "__asMapping",
        param,
        "a Mapping, FrameSet, Plot or Plot3D",
    )
    .map(|m| m.inner)
}

/// The Frame, Mapping, FrameSet, Plot or Plot3D `value` holds, for writing.
fn object_arg(value: &JsValue, param: &str) -> Result<starlink_ast::AnyObject, JsValue> {
    let wanted = "a Frame, Mapping, FrameSet, Plot or Plot3D";
    if has_method(value, "__asFrame") {
        let frame = copy_arg::<Frame>(value, "__asFrame", param, wanted)?;
        Ok(objects::frame_to_any(frame.inner.as_ref())?)
    } else {
        let mapping = copy_arg::<Mapping>(value, "__asMapping", param, wanted)?;
        Ok(objects::mapping_to_any(mapping.inner.as_ref())?)
    }
}

/// The Frame of `frameset` that `value` names: a number, `"base"` or
/// `"current"`.
fn frame_ref_arg(
    frameset: &AstFrameSet,
    value: &JsValue,
    param: &str,
) -> Result<FrameRef, JsValue> {
    if let Some(x) = value.as_f64() {
        return Ok(frameset::frame_ref(frameset, Which::Number(x))?);
    }
    if let Some(name) = value.as_string() {
        return Ok(frameset::frame_ref(frameset, Which::Name(&name))?);
    }
    Err(type_error(format!(
        "{param} must be a frame number, \"base\" or \"current\""
    )))
}

/// A check that each of `arrays`, named `what` and numbered from 1 in a
/// fault, is a `Float64Array`.
fn float64_arrays(arrays: &[Float64Array], what: &str) -> Result<(), JsValue> {
    for (i, array) in arrays.iter().enumerate() {
        if !array.is_instance_of::<Float64Array>() {
            return Err(type_error(format!(
                "{what} {} is not a Float64Array",
                i + 1
            )));
        }
    }
    Ok(())
}

fn lengths(arrays: &[Float64Array]) -> Vec<usize> {
    arrays.iter().map(|a| a.length() as usize).collect()
}

/// `buffer` cut into consecutive slices of `lengths`.
fn cut<'a>(mut buffer: &'a [f64], lengths: &[usize]) -> Vec<&'a [f64]> {
    lengths
        .iter()
        .map(|&n| {
            let (head, tail) = buffer.split_at(n);
            buffer = tail;
            head
        })
        .collect()
}

/// `buffer` cut into consecutive mutable slices of `lengths`.
fn cut_mut<'a>(mut buffer: &'a mut [f64], lengths: &[usize]) -> Vec<&'a mut [f64]> {
    lengths
        .iter()
        .map(|&n| {
            let (head, tail) = std::mem::take(&mut buffer).split_at_mut(n);
            buffer = tail;
            head
        })
        .collect()
}

/// `values` as a JavaScript array of numbers.
fn numbers(values: &[f64]) -> Array {
    values.iter().map(|&x| JsValue::from_f64(x)).collect()
}

/// `values`, axis numbers or counts, as a JavaScript array of numbers.
fn counts(values: &[usize]) -> Array {
    values.iter().map(|&n| JsValue::from(n)).collect()
}

/// `value`, or `null`.
fn nullable<T: Into<JsValue>>(value: Option<T>) -> JsValue {
    value.map_or(JsValue::NULL, Into::into)
}

/// A plain object with `entries` as its properties.
fn record(entries: &[(&str, &JsValue)]) -> Result<JsValue, JsValue> {
    let object = Object::new();
    for (key, value) in entries {
        Reflect::set(&object, &JsValue::from_str(key), value)?;
    }
    Ok(object.into())
}

/// The wrapper for an object in the role JavaScript gives it.
fn wrapped(object: Wrapped) -> JsValue {
    match object {
        Wrapped::FrameSet(inner) => FrameSet { inner: *inner }.into(),
        Wrapped::Frame(inner) => Frame { inner }.into(),
        Wrapped::Mapping(inner) => Mapping { inner }.into(),
        Wrapped::Plot(inner) => plot::Plot { inner: *inner }.into(),
        Wrapped::Plot3D(inner) => plot::Plot3D { inner: *inner }.into(),
    }
}

// ------------------------------------------------------------------------
// The methods shared between classes
// ------------------------------------------------------------------------

/// The attribute methods: on Frame, Mapping, FrameSet, Plot and FitsChan,
/// each applied to what the class's `attribute_target` and `attribute_view`
/// return. A class with a `get` of its own, as Plot has, takes the form
/// `without get`.
macro_rules! attribute_methods {
    ($ty:ident) => {
        #[wasm_bindgen]
        impl $ty {
            /// An attribute's value, as the text AST formats it.
            pub fn get(&mut self, name: &str) -> Result<String, JsValue> {
                lib(self.attribute_target().get_attribute(name))
            }
        }

        attribute_methods!($ty, without get);
    };
    ($ty:ident, without get) => {
        #[wasm_bindgen]
        impl $ty {
            /// Sets attributes from a comma-separated list of `name=value`
            /// settings, as AST's `astSet` does.
            pub fn set(&mut self, settings: &str) -> Result<(), JsValue> {
                lib(self.attribute_target().set_attributes(settings))
            }

            /// Whether an attribute has been set.
            pub fn test(&self, name: &str) -> Result<bool, JsValue> {
                lib(self.attribute_view().test_attribute(name))
            }

            /// Whether `get(name)` would return a value; never throws for a name.
            pub fn has(&mut self, name: &str) -> bool {
                self.attribute_target().has_attribute(name)
            }

            /// Clears the attributes of a comma-separated list of names.
            pub fn clear(&mut self, names: &str) -> Result<(), JsValue> {
                lib(self.attribute_target().clear_attributes(names))
            }

            /// Sets one attribute; a number is written as JavaScript prints
            /// it and a boolean as 1 or 0, and a comma in a string is part of
            /// the value.
            #[wasm_bindgen(js_name = setAttr)]
            pub fn set_attr(
                &mut self,
                name: &str,
                #[wasm_bindgen(unchecked_param_type = "string | number | boolean")] value: JsValue,
            ) -> Result<(), JsValue> {
                let text;
                let value = if let Some(s) = value.as_string() {
                    text = s;
                    AttrValue::Text(&text)
                } else if let Some(x) = value.as_f64() {
                    AttrValue::Number(x)
                } else if let Some(b) = value.as_bool() {
                    AttrValue::Bool(b)
                } else {
                    return Err(type_error(
                        "value must be a string, number or boolean".to_string(),
                    ));
                };
                Ok(objects::set_attr(self.attribute_target(), name, value)?)
            }

            /// `Number(get(name))`: NaN for a value that is not a number, and
            /// for blank text, which `Number` reads as 0.
            #[wasm_bindgen(js_name = getNumber)]
            pub fn get_number(&mut self, name: &str) -> Result<f64, JsValue> {
                let text = JsString::from(lib(self.attribute_target().get_attribute(name))?);
                // JavaScript's trim removes the white space Number ignores.
                if text.trim().length() == 0 {
                    return Ok(f64::NAN);
                }
                // Unary `+` on a string is JavaScript's `Number(text)`.
                Ok(JsValue::from(text).unchecked_into_f64())
            }

            /// Whether `get(name)` is `"1"`.
            #[wasm_bindgen(js_name = getBoolean)]
            pub fn get_boolean(&mut self, name: &str) -> Result<bool, JsValue> {
                Ok(lib(self.attribute_target().get_attribute(name))? == "1")
            }
        }
    };
}

/// The Frame methods: on Frame, and on FrameSet applied to its current Frame
/// as AST applies them, each through the class's `frame_view` and
/// `frame_view_mut`.
macro_rules! frame_methods {
    ($ty:ident) => {
        #[wasm_bindgen]
        impl $ty {
            /// The number of axes.
            #[wasm_bindgen(getter)]
            pub fn naxes(&self) -> usize {
                self.frame_view().naxes()
            }

            /// `value` on `axis`, from 1, formatted as the axis formats it.
            pub fn format(&self, axis: f64, value: f64) -> Result<String, JsValue> {
                let frame = self.frame_view();
                let axis = frameset::axis(frame.naxes(), axis)?;
                lib(frame.format(axis, value))
            }

            /// `point` formatted on every axis, one string each.
            #[wasm_bindgen(js_name = formatPoint)]
            pub fn format_point(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] point: &[f64],
            ) -> Result<Vec<String>, JsValue> {
                Ok(points::format_point(self.frame_view(), point)?)
            }

            /// The value `text` gives on `axis`, from 1, and how many
            /// characters were read.
            #[wasm_bindgen(unchecked_return_type = "Unformatted")]
            pub fn unformat(&self, axis: f64, text: &str) -> Result<JsValue, JsValue> {
                let frame = self.frame_view();
                let axis = frameset::axis(frame.naxes(), axis)?;
                let (value, nchars) = lib(frame.unformat(axis, text))?;
                record(&[
                    ("value", &JsValue::from_f64(points::nan_for_bad(value))),
                    ("nchars", &JsValue::from(nchars)),
                ])
            }

            /// `point` normalized into the axes' usual ranges.
            #[wasm_bindgen(unchecked_return_type = "number[]")]
            pub fn norm(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] point: &[f64],
            ) -> Result<Array, JsValue> {
                let frame = self.frame_view();
                points::check_point(point, frame.naxes(), "the point")?;
                let mut point = point.to_vec();
                lib(frame.norm(&mut point))?;
                points::nans_for_bad(&mut point);
                Ok(numbers(&point))
            }

            /// The distance between `a` and `b`, along the geodesic joining
            /// them.
            pub fn distance(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] a: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] b: &[f64],
            ) -> Result<f64, JsValue> {
                let frame = self.frame_view();
                points::check_point(a, frame.naxes(), "a")?;
                points::check_point(b, frame.naxes(), "b")?;
                Ok(points::nan_for_bad(lib(frame.distance(a, b))?))
            }

            /// The point `offset` along the geodesic from `a` towards `b`.
            #[wasm_bindgen(unchecked_return_type = "number[]")]
            pub fn offset(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] a: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] b: &[f64],
                offset: f64,
            ) -> Result<Array, JsValue> {
                let frame = self.frame_view();
                points::check_point(a, frame.naxes(), "a")?;
                points::check_point(b, frame.naxes(), "b")?;
                let mut point = lib(frame.offset(a, b, offset))?;
                points::nans_for_bad(&mut point);
                Ok(numbers(&point))
            }

            /// The point `offset` from `a` along the geodesic leaving it at
            /// `angle`, and the geodesic's direction there.
            #[wasm_bindgen(unchecked_return_type = "Offset2")]
            pub fn offset2(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] a: &[f64],
                angle: f64,
                offset: f64,
            ) -> Result<JsValue, JsValue> {
                let frame = self.frame_view();
                points::check_point(a, frame.naxes(), "a")?;
                let (mut point, angle) = lib(frame.offset2(a, angle, offset))?;
                points::nans_for_bad(&mut point);
                record(&[
                    ("point", &numbers(&point)),
                    ("angle", &JsValue::from_f64(points::nan_for_bad(angle))),
                ])
            }

            /// The angle at `b` between the geodesics to `a` and to `c`.
            pub fn angle(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] a: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] b: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] c: &[f64],
            ) -> Result<f64, JsValue> {
                let frame = self.frame_view();
                points::check_point(a, frame.naxes(), "a")?;
                points::check_point(b, frame.naxes(), "b")?;
                points::check_point(c, frame.naxes(), "c")?;
                Ok(points::nan_for_bad(lib(frame.angle(a, b, c))?))
            }

            /// The angle from `axis`, from 1, to the geodesic from `a` to
            /// `b`.
            #[wasm_bindgen(js_name = axAngle)]
            pub fn ax_angle(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] a: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] b: &[f64],
                axis: f64,
            ) -> Result<f64, JsValue> {
                let frame = self.frame_view();
                points::check_point(a, frame.naxes(), "a")?;
                points::check_point(b, frame.naxes(), "b")?;
                let axis = frameset::axis(frame.naxes(), axis)?;
                Ok(points::nan_for_bad(lib(frame.ax_angle(a, b, axis))?))
            }

            /// The distance from `v1` to `v2` on `axis`, from 1.
            #[wasm_bindgen(js_name = axDistance)]
            pub fn ax_distance(&self, axis: f64, v1: f64, v2: f64) -> Result<f64, JsValue> {
                let frame = self.frame_view();
                let axis = frameset::axis(frame.naxes(), axis)?;
                Ok(points::nan_for_bad(lib(frame.ax_distance(axis, v1, v2))?))
            }

            /// The value `dist` from `v` on `axis`, from 1.
            #[wasm_bindgen(js_name = axOffset)]
            pub fn ax_offset(&self, axis: f64, v: f64, dist: f64) -> Result<f64, JsValue> {
                let frame = self.frame_view();
                let axis = frameset::axis(frame.naxes(), axis)?;
                Ok(points::nan_for_bad(lib(frame.ax_offset(axis, v, dist))?))
            }

            /// `c` resolved against the geodesic from `a` through `b`: the
            /// closest point on it, the distance from `a` along it, and the
            /// distance from it to `c`.
            #[wasm_bindgen(unchecked_return_type = "Resolved")]
            pub fn resolve(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] a: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] b: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] c: &[f64],
            ) -> Result<JsValue, JsValue> {
                let frame = self.frame_view();
                points::check_point(a, frame.naxes(), "a")?;
                points::check_point(b, frame.naxes(), "b")?;
                points::check_point(c, frame.naxes(), "c")?;
                let (mut point, d1, d2) = lib(frame.resolve(a, b, c))?;
                points::nans_for_bad(&mut point);
                record(&[
                    ("point", &numbers(&point)),
                    ("d1", &JsValue::from_f64(points::nan_for_bad(d1))),
                    ("d2", &JsValue::from_f64(points::nan_for_bad(d2))),
                ])
            }

            /// Where the geodesic through `a1` and `a2` crosses the one
            /// through `b1` and `b2`.
            #[wasm_bindgen(unchecked_return_type = "number[]")]
            pub fn intersect(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] a1: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] a2: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] b1: &[f64],
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] b2: &[f64],
            ) -> Result<Array, JsValue> {
                let frame = self.frame_view();
                for (point, name) in [(a1, "a1"), (a2, "a2"), (b1, "b1"), (b2, "b2")] {
                    points::check_point(point, frame.naxes(), name)?;
                }
                let mut point = lib(frame.intersect(a1, a2, b1, b2))?;
                points::nans_for_bad(&mut point);
                Ok(numbers(&point))
            }

            /// The conversion from these coordinates to those of `to`, or
            /// `null` if there is none; `domainList` is a comma-separated
            /// list of the Domains to go through, in order of preference.
            /// A FrameSet this is called on, or given, is searched through
            /// every Frame, and the Frame used becomes this FrameSet's base
            /// Frame.
            #[wasm_bindgen(unchecked_return_type = "FrameSet | null")]
            pub fn convert(
                &mut self,
                #[wasm_bindgen(unchecked_param_type = "FrameLike")] to: JsValue,
                #[wasm_bindgen(js_name = "domainList")] domain_list: Option<String>,
            ) -> Result<JsValue, JsValue> {
                let mut to = frame_arg(&to, "to")?;
                let list = options(&domain_list);
                let domains: &[&str] = if list.is_empty() { &[] } else { &[list] };
                let found = lib(self.frame_view_mut().convert_to(to.as_mut(), domains))?;
                Ok(nullable(found.map(|inner| FrameSet { inner })))
            }

            /// A FrameSet from these coordinates to a system that matches
            /// `template`, or `null` if there is none; `domainList` is a
            /// comma-separated list of the Domains to prefer. Called on a
            /// FrameSet, the Frame matched becomes its current Frame.
            #[wasm_bindgen(js_name = findFrame, unchecked_return_type = "FrameSet | null")]
            pub fn find_frame(
                &mut self,
                #[wasm_bindgen(unchecked_param_type = "FrameLike")] template: JsValue,
                #[wasm_bindgen(js_name = "domainList")] domain_list: Option<String>,
            ) -> Result<JsValue, JsValue> {
                let template = frame_arg(&template, "template")?;
                let found = lib(self
                    .frame_view_mut()
                    .find_frame_template(template.as_ref(), options(&domain_list)))?;
                Ok(nullable(found.map(|inner| FrameSet { inner })))
            }

            /// A Frame of the axes `axes`, from 1, and the Mapping from these
            /// coordinates to it.
            #[wasm_bindgen(js_name = pickAxes, unchecked_return_type = "PickedAxes")]
            pub fn pick_axes(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] axes: &[f64],
            ) -> Result<JsValue, JsValue> {
                let (frame, map) = objects::pick_axes(self.frame_view(), axes)?;
                record(&[
                    ("frame", &Frame { inner: frame }.into()),
                    ("map", &Mapping { inner: map }.into()),
                ])
            }
        }
    };
}

/// The Mapping methods: on Mapping, and on FrameSet applied to its
/// base-to-current Mapping, each through the class's `mapping_view` and
/// `mapping_view_mut`.
macro_rules! mapping_methods {
    ($ty:ident) => {
        #[wasm_bindgen]
        impl $ty {
            /// The number of inputs.
            #[wasm_bindgen(getter)]
            pub fn nin(&self) -> usize {
                self.mapping_view().nin()
            }

            /// The number of outputs.
            #[wasm_bindgen(getter)]
            pub fn nout(&self) -> usize {
                self.mapping_view().nout()
            }

            /// Inverts this object in place; on a FrameSet, swaps the base
            /// and current Frames.
            pub fn invert(&mut self) {
                self.mapping_view_mut().invert();
            }

            /// Transforms points, one array per axis, NaN for a bad value:
            /// forward, `nin` arrays in and `nout` out, or inverse, the
            /// reverse. `outputs`, when given, are filled and returned.
            pub fn tran(
                &self,
                inputs: Vec<Float64Array>,
                forward: Option<bool>,
                outputs: Option<Vec<Float64Array>>,
            ) -> Result<Vec<Float64Array>, JsValue> {
                let forward = forward.unwrap_or(true);
                let mapping = self.mapping_view();
                float64_arrays(&inputs, "input array")?;
                let in_lengths = lengths(&inputs);
                let mut in_buffer = vec![0.0; in_lengths.iter().sum()];
                for (array, values) in inputs.iter().zip(cut_mut(&mut in_buffer, &in_lengths)) {
                    array.copy_to(values);
                }
                let out_lengths = match &outputs {
                    Some(outputs) => {
                        float64_arrays(outputs, "output array")?;
                        lengths(outputs)
                    }
                    None => {
                        let (_, nout) = points::tran_counts(mapping, forward);
                        vec![in_lengths.first().copied().unwrap_or(0); nout]
                    }
                };
                let mut out_buffer = vec![0.0; out_lengths.iter().sum()];
                let mut out_values = cut_mut(&mut out_buffer, &out_lengths);
                points::tran(
                    mapping,
                    &cut(&in_buffer, &in_lengths),
                    forward,
                    &mut out_values,
                )?;
                let outputs = outputs.unwrap_or_else(|| {
                    out_lengths
                        .iter()
                        .map(|&n| Float64Array::new_with_length(n as u32))
                        .collect()
                });
                for (array, values) in outputs.iter().zip(out_values) {
                    array.copy_from(values);
                }
                Ok(outputs)
            }

            /// Transforms one point, NaN for a bad coordinate: into `out`,
            /// filled and returned, when it is given, or else a new array.
            #[wasm_bindgen(js_name = tranPoint, unchecked_return_type = "number[] | Float64Array")]
            pub fn tran_point(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] point: &[f64],
                forward: Option<bool>,
                out: Option<Float64Array>,
            ) -> Result<JsValue, JsValue> {
                let forward = forward.unwrap_or(true);
                let mapping = self.mapping_view();
                match out {
                    Some(out) => {
                        if !out.is_instance_of::<Float64Array>() {
                            return Err(type_error("out must be a Float64Array".to_string()));
                        }
                        let mut values = vec![0.0; out.length() as usize];
                        points::tran_point(mapping, point, forward, &mut values)?;
                        out.copy_from(&values);
                        Ok(out.into())
                    }
                    None => {
                        let (_, nout) = points::tran_counts(mapping, forward);
                        let mut values = vec![0.0; nout];
                        points::tran_point(mapping, point, forward, &mut values)?;
                        Ok(numbers(&values).into())
                    }
                }
            }

            /// The outputs, from 1, that depend only on the inputs `inAxes`,
            /// from 1, and the Mapping from those inputs to them; `null` if
            /// the inputs cannot be split off.
            #[wasm_bindgen(js_name = mapSplit, unchecked_return_type = "Split | null")]
            pub fn map_split(
                &self,
                #[wasm_bindgen(js_name = "inAxes", unchecked_param_type = "ArrayLike<number>")]
                in_axes: &[f64],
            ) -> Result<JsValue, JsValue> {
                match objects::map_split(self.mapping_view(), in_axes)? {
                    Some((out_axes, map)) => record(&[
                        ("outAxes", &counts(&out_axes)),
                        ("map", &Mapping { inner: map }.into()),
                    ]),
                    None => Ok(JsValue::NULL),
                }
            }

            /// The rate of change of output `ax1` with input `ax2`, both from
            /// 1, at the input position `at`.
            pub fn rate(
                &self,
                #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] at: &[f64],
                ax1: f64,
                ax2: f64,
            ) -> Result<f64, JsValue> {
                let mapping = self.mapping_view();
                points::check_point(at, mapping.nin(), "at")?;
                let ax1 = frameset::axis(mapping.nout(), ax1)?;
                let ax2 = frameset::axis(mapping.nin(), ax2)?;
                Ok(points::nan_for_bad(lib(mapping.rate(at, ax1, ax2))?))
            }
        }
    };
}

/// The FrameSet methods: on FrameSet, Plot and Plot3D, each through the class's own
/// FrameSet operations (`FrameSetOps`), so that a Plot's overrides of them
/// are kept. The class holds its object in `inner`.
macro_rules! frameset_methods {
    ($ty:ident) => {
        #[wasm_bindgen]
        impl $ty {
            /// The number of Frames.
            #[wasm_bindgen(getter)]
            pub fn nframe(&self) -> usize {
                FrameSetOps::frameset(&self.inner).nframe()
            }

            /// The index of the base Frame, from 1.
            #[wasm_bindgen(getter)]
            pub fn base(&self) -> usize {
                FrameSetOps::frameset(&self.inner).base_index()
            }

            #[wasm_bindgen(setter)]
            pub fn set_base(
                &mut self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] which: JsValue,
            ) -> Result<(), JsValue> {
                let which = frame_ref_arg(FrameSetOps::frameset(&self.inner), &which, "base")?;
                lib(FrameSetOps::set_base(&mut self.inner, which))
            }

            /// The index of the current Frame, from 1.
            #[wasm_bindgen(getter)]
            pub fn current(&self) -> usize {
                FrameSetOps::frameset(&self.inner).current_index()
            }

            #[wasm_bindgen(setter)]
            pub fn set_current(
                &mut self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] which: JsValue,
            ) -> Result<(), JsValue> {
                let which = frame_ref_arg(FrameSetOps::frameset(&self.inner), &which, "current")?;
                lib(FrameSetOps::set_current(&mut self.inner, which))
            }

            /// A copy of a Frame.
            pub fn frame(
                &self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] which: JsValue,
            ) -> Result<Frame, JsValue> {
                let which = frame_ref_arg(FrameSetOps::frameset(&self.inner), &which, "which")?;
                Ok(Frame {
                    inner: lib(FrameSetOps::frameset(&self.inner).frame(which))?.snapshot(),
                })
            }

            /// Adds a copy of `frame`, joined to Frame `iframe` by a copy of `map`; a
            /// FrameSet given as `frame` has all its Frames added.
            #[wasm_bindgen(js_name = addFrame)]
            pub fn add_frame(
                &mut self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] iframe: JsValue,
                #[wasm_bindgen(unchecked_param_type = "MappingLike")] map: JsValue,
                #[wasm_bindgen(unchecked_param_type = "FrameLike")] frame: JsValue,
            ) -> Result<(), JsValue> {
                let anchor = frame_ref_arg(FrameSetOps::frameset(&self.inner), &iframe, "iframe")?;
                let map = mapping_arg(&map, "map")?;
                let frame = frame_arg(&frame, "frame")?;
                Ok(frameset::add_frame(&mut self.inner, anchor, map, frame)?)
            }

            /// Removes a Frame.
            #[wasm_bindgen(js_name = removeFrame)]
            pub fn remove_frame(
                &mut self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] iframe: JsValue,
            ) -> Result<(), JsValue> {
                let which = frame_ref_arg(FrameSetOps::frameset(&self.inner), &iframe, "iframe")?;
                lib(FrameSetOps::remove_frame(&mut self.inner, which))
            }

            /// Follows the Mapping to Frame `iframe` with a copy of `map`.
            #[wasm_bindgen(js_name = remapFrame)]
            pub fn remap_frame(
                &mut self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] iframe: JsValue,
                #[wasm_bindgen(unchecked_param_type = "MappingLike")] map: JsValue,
            ) -> Result<(), JsValue> {
                let which = frame_ref_arg(FrameSetOps::frameset(&self.inner), &iframe, "iframe")?;
                let map = mapping_arg(&map, "map")?;
                lib(FrameSetOps::remap_frame(&mut self.inner, which, map))
            }

            /// The Mapping from Frame `from` to Frame `to`.
            pub fn mapping(
                &self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] from: JsValue,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] to: JsValue,
            ) -> Result<Mapping, JsValue> {
                let from = frame_ref_arg(FrameSetOps::frameset(&self.inner), &from, "from")?;
                let to = frame_ref_arg(FrameSetOps::frameset(&self.inner), &to, "to")?;
                Ok(Mapping {
                    inner: lib(FrameSetOps::frameset(&self.inner).mapping(from, to))?,
                })
            }

            /// The index of the first Frame whose `Ident` is `ident`, or `null`.
            #[wasm_bindgen(js_name = findIdent, unchecked_return_type = "number | null")]
            pub fn find_ident(&self, ident: &str) -> JsValue {
                nullable(frameset::find_ident(
                    FrameSetOps::frameset(&self.inner),
                    ident,
                ))
            }

            /// `get(name)` on a Frame itself, leaving the FrameSet unchanged.
            #[wasm_bindgen(js_name = frameAttr)]
            pub fn frame_attr(
                &self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] which: JsValue,
                name: &str,
            ) -> Result<String, JsValue> {
                let which = frame_ref_arg(FrameSetOps::frameset(&self.inner), &which, "which")?;
                Ok(frameset::frame_attr(&self.inner, which, name)?)
            }

            /// `isA(className)` on a Frame itself.
            #[wasm_bindgen(js_name = frameIsA)]
            pub fn frame_is_a(
                &self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] which: JsValue,
                #[wasm_bindgen(js_name = "className")] class_name: &str,
            ) -> Result<bool, JsValue> {
                let which = frame_ref_arg(FrameSetOps::frameset(&self.inner), &which, "which")?;
                Ok(frameset::frame_is_a(&self.inner, which, class_name)?)
            }

            /// `set(settings)` as if Frame `which` were current, with `current`
            /// restored afterwards whether or not the settings succeed.
            #[wasm_bindgen(js_name = setFrameAttr)]
            pub fn set_frame_attr(
                &mut self,
                #[wasm_bindgen(unchecked_param_type = "FrameRef")] which: JsValue,
                settings: &str,
            ) -> Result<(), JsValue> {
                let which = frame_ref_arg(FrameSetOps::frameset(&self.inner), &which, "which")?;
                Ok(frameset::set_frame_attributes(
                    &mut self.inner,
                    which,
                    settings,
                )?)
            }

            /// The AST class name.
            #[wasm_bindgen(getter = class)]
            pub fn class_name(&self) -> String {
                frame_class_name(&self.inner).to_string()
            }

            /// Whether this is of class `className` or of one derived from it; it
            /// describes this object, not its current Frame.
            #[wasm_bindgen(js_name = isA)]
            pub fn is_a(
                &self,
                #[wasm_bindgen(js_name = "className")] class_name: &str,
            ) -> Result<bool, JsValue> {
                Ok(objects::is_a(frame_class_name(&self.inner), class_name)?)
            }

            /// A copy with every Mapping between its Frames simplified.
            pub fn simplify(&self) -> Result<$ty, JsValue> {
                Ok($ty {
                    inner: frameset::simplify(&self.inner)?,
                })
            }

            /// A deep copy.
            pub fn copy(&self) -> $ty {
                $ty {
                    inner: self.inner.clone(),
                }
            }

            #[wasm_bindgen(js_name = "__asFrame", skip_typescript)]
            pub fn as_frame(&self) -> Frame {
                Frame {
                    inner: Box::new(self.inner.clone()),
                }
            }

            #[wasm_bindgen(js_name = "__asMapping", skip_typescript)]
            pub fn as_mapping(&self) -> Mapping {
                Mapping {
                    inner: Box::new(self.inner.clone()),
                }
            }
        }
    };
}

// ------------------------------------------------------------------------
// Frame
// ------------------------------------------------------------------------

/// A coordinate system of any Frame class; `class` names it.
#[wasm_bindgen]
pub struct Frame {
    inner: Box<dyn AstFrame>,
}

impl Frame {
    fn frame_view(&self) -> &dyn AstFrame {
        self.inner.as_ref()
    }

    fn frame_view_mut(&mut self) -> &mut dyn AstFrame {
        self.inner.as_mut()
    }

    fn attribute_target(&mut self) -> &mut dyn AstFrame {
        self.inner.as_mut()
    }

    fn attribute_view(&self) -> &dyn AstFrame {
        self.inner.as_ref()
    }
}

#[wasm_bindgen]
impl Frame {
    /// A Frame of `naxes` axes, with `options` applied as `set` applies them.
    #[wasm_bindgen(constructor)]
    pub fn new(naxes: f64, options: Option<String>) -> Result<Frame, JsValue> {
        Ok(Frame {
            inner: objects::new_frame(naxes, self::options(&options))?,
        })
    }

    /// A SkyFrame.
    pub fn sky(options: Option<String>) -> Result<Frame, JsValue> {
        Ok(Frame {
            inner: objects::sky_frame(self::options(&options))?,
        })
    }

    /// A SpecFrame.
    pub fn spec(options: Option<String>) -> Result<Frame, JsValue> {
        Ok(Frame {
            inner: objects::spec_frame(self::options(&options))?,
        })
    }

    /// A DSBSpecFrame, the spectral axis of a dual sideband instrument.
    #[wasm_bindgen(js_name = dsbSpec)]
    pub fn dsb_spec(options: Option<String>) -> Result<Frame, JsValue> {
        Ok(Frame {
            inner: objects::dsb_spec_frame(self::options(&options))?,
        })
    }

    /// A FluxFrame: a flux or surface brightness, all of it measured at the
    /// spectral position `specVal`, which is given in the system and units
    /// of the SpecFrame or DSBSpecFrame `specFrame`.
    ///
    /// Without `specVal`, `convert` finds conversions between units of one
    /// flux system, such as Jy and mJy, but not between systems.
    /// Without `specFrame`, `specVal` is in Hz for a flux per unit
    /// frequency and in Angstrom for one per unit wavelength.
    pub fn flux(
        #[wasm_bindgen(js_name = "specVal", unchecked_optional_param_type = "number | null")]
        spec_val: Option<f64>,
        #[wasm_bindgen(
            js_name = "specFrame",
            unchecked_optional_param_type = "FrameLike | null"
        )]
        spec_frame: JsValue,
        #[wasm_bindgen(unchecked_optional_param_type = "string | null")] options: Option<String>,
    ) -> Result<Frame, JsValue> {
        let spec_frame = if spec_frame.is_null_or_undefined() {
            None
        } else {
            Some(frame_arg(&spec_frame, "specFrame")?)
        };
        Ok(Frame {
            inner: objects::flux_frame(spec_val, spec_frame.as_deref(), self::options(&options))?,
        })
    }

    /// A SpecFluxFrame: the axis of the SpecFrame or DSBSpecFrame `spec`
    /// followed by that of the FluxFrame `flux`, each flux being measured at
    /// the spectral position beside it.
    #[wasm_bindgen(js_name = specFlux)]
    pub fn spec_flux(
        #[wasm_bindgen(unchecked_param_type = "FrameLike")] spec: JsValue,
        #[wasm_bindgen(unchecked_param_type = "FrameLike")] flux: JsValue,
        options: Option<String>,
    ) -> Result<Frame, JsValue> {
        let spec = frame_arg(&spec, "spec")?;
        let flux = frame_arg(&flux, "flux")?;
        Ok(Frame {
            inner: objects::spec_flux_frame(spec.as_ref(), flux.as_ref(), self::options(&options))?,
        })
    }

    /// A TimeFrame.
    pub fn time(options: Option<String>) -> Result<Frame, JsValue> {
        Ok(Frame {
            inner: objects::time_frame(self::options(&options))?,
        })
    }

    /// A CmpFrame: the axes of `a` followed by those of `b`.
    pub fn compound(
        #[wasm_bindgen(unchecked_param_type = "FrameLike")] a: JsValue,
        #[wasm_bindgen(unchecked_param_type = "FrameLike")] b: JsValue,
        options: Option<String>,
    ) -> Result<Frame, JsValue> {
        let a = frame_arg(&a, "a")?;
        let b = frame_arg(&b, "b")?;
        Ok(Frame {
            inner: objects::cmp_frame(a.as_ref(), b.as_ref(), self::options(&options))?,
        })
    }

    /// The AST class name.
    #[wasm_bindgen(getter = class)]
    pub fn class_name(&self) -> String {
        frame_class_name(self.inner.as_ref()).to_string()
    }

    /// Whether this is of class `className` or of one derived from it.
    #[wasm_bindgen(js_name = isA)]
    pub fn is_a(
        &self,
        #[wasm_bindgen(js_name = "className")] class_name: &str,
    ) -> Result<bool, JsValue> {
        Ok(objects::is_a(
            frame_class_name(self.inner.as_ref()),
            class_name,
        )?)
    }

    /// A deep copy.
    pub fn copy(&self) -> Frame {
        Frame {
            inner: self.inner.snapshot(),
        }
    }

    #[wasm_bindgen(js_name = "__asFrame", skip_typescript)]
    pub fn as_frame(&self) -> Frame {
        self.copy()
    }
}

attribute_methods!(Frame);
frame_methods!(Frame);

// ------------------------------------------------------------------------
// Mapping
// ------------------------------------------------------------------------

/// A transformation of any Mapping class; `class` names it.
#[wasm_bindgen]
pub struct Mapping {
    inner: Box<dyn AstMapping>,
}

impl Mapping {
    fn mapping_view(&self) -> &dyn AstMapping {
        self.inner.as_ref()
    }

    fn mapping_view_mut(&mut self) -> &mut dyn AstMapping {
        self.inner.as_mut()
    }

    fn attribute_target(&mut self) -> &mut dyn AstMapping {
        self.inner.as_mut()
    }

    fn attribute_view(&self) -> &dyn AstMapping {
        self.inner.as_ref()
    }
}

#[wasm_bindgen]
impl Mapping {
    /// A UnitMap: `ncoord` coordinates unchanged.
    pub fn unit(ncoord: f64) -> Result<Mapping, JsValue> {
        Ok(Mapping {
            inner: objects::unit_map(ncoord)?,
        })
    }

    /// A ShiftMap: each coordinate plus its shift.
    pub fn shift(
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] shifts: &[f64],
    ) -> Result<Mapping, JsValue> {
        Ok(Mapping {
            inner: objects::shift_map(shifts)?,
        })
    }

    /// A ZoomMap: `ncoord` coordinates each multiplied by `factor`.
    pub fn zoom(ncoord: f64, factor: f64) -> Result<Mapping, JsValue> {
        Ok(Mapping {
            inner: objects::zoom_map(ncoord, factor)?,
        })
    }

    /// A WinMap: the box from `ina` to `inb` onto the box from `outa` to
    /// `outb`.
    pub fn window(
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] ina: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] inb: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] outa: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] outb: &[f64],
    ) -> Result<Mapping, JsValue> {
        Ok(Mapping {
            inner: objects::win_map(ina, inb, outa, outb)?,
        })
    }

    /// A MatrixMap of `nout` rows of `nin` elements, row by row.
    pub fn matrix(
        nin: f64,
        nout: f64,
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] elements: &[f64],
    ) -> Result<Mapping, JsValue> {
        Ok(Mapping {
            inner: objects::matrix_map(nin, nout, elements)?,
        })
    }

    /// A diagonal MatrixMap.
    pub fn diagonal(
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] diag: &[f64],
    ) -> Result<Mapping, JsValue> {
        Ok(Mapping {
            inner: objects::diagonal_map(diag)?,
        })
    }

    /// A PermMap: a positive entry names an axis, from 1, a negative entry
    /// `-i` takes `constants[i - 1]`, and zero gives a bad value.
    pub fn perm(
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] inperm: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] outperm: &[f64],
        #[wasm_bindgen(unchecked_optional_param_type = "ArrayLike<number>")] constants: Option<
            Vec<f64>,
        >,
    ) -> Result<Mapping, JsValue> {
        Ok(Mapping {
            inner: objects::perm_map(inperm, outperm, &constants.unwrap_or_default())?,
        })
    }

    /// A LutMap: the table `lut`, its first entry at input `start` and the
    /// rest every `inc`.
    pub fn lut(
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] lut: &[f64],
        start: f64,
        inc: f64,
    ) -> Result<Mapping, JsValue> {
        Ok(Mapping {
            inner: objects::lut_map(lut, start, inc)?,
        })
    }

    /// `a` followed by `b`.
    pub fn series(
        #[wasm_bindgen(unchecked_param_type = "MappingLike")] a: JsValue,
        #[wasm_bindgen(unchecked_param_type = "MappingLike")] b: JsValue,
    ) -> Result<Mapping, JsValue> {
        let a = mapping_arg(&a, "a")?;
        let b = mapping_arg(&b, "b")?;
        Ok(Mapping {
            inner: objects::series(a.as_ref(), b.as_ref())?,
        })
    }

    /// `a` and `b` side by side: the inputs of `a` then those of `b`.
    pub fn parallel(
        #[wasm_bindgen(unchecked_param_type = "MappingLike")] a: JsValue,
        #[wasm_bindgen(unchecked_param_type = "MappingLike")] b: JsValue,
    ) -> Result<Mapping, JsValue> {
        let a = mapping_arg(&a, "a")?;
        let b = mapping_arg(&b, "b")?;
        Ok(Mapping {
            inner: objects::parallel(a.as_ref(), b.as_ref())?,
        })
    }

    /// The AST class name.
    #[wasm_bindgen(getter = class)]
    pub fn class_name(&self) -> String {
        mapping_class_name(self.inner.as_ref()).to_string()
    }

    /// Whether this is of class `className` or of one derived from it.
    #[wasm_bindgen(js_name = isA)]
    pub fn is_a(
        &self,
        #[wasm_bindgen(js_name = "className")] class_name: &str,
    ) -> Result<bool, JsValue> {
        Ok(objects::is_a(
            mapping_class_name(self.inner.as_ref()),
            class_name,
        )?)
    }

    /// A simplified copy.
    pub fn simplify(&self) -> Result<Mapping, JsValue> {
        Ok(Mapping {
            inner: lib(self.inner.simplify())?,
        })
    }

    /// A deep copy.
    pub fn copy(&self) -> Mapping {
        Mapping {
            inner: self.inner.clone_box(),
        }
    }

    #[wasm_bindgen(js_name = "__asMapping", skip_typescript)]
    pub fn as_mapping(&self) -> Mapping {
        self.copy()
    }
}

attribute_methods!(Mapping);
mapping_methods!(Mapping);

// ------------------------------------------------------------------------
// FrameSet
// ------------------------------------------------------------------------

/// Frames joined by Mappings: a Frame acting as its current Frame, and a
/// Mapping acting as its base-to-current Mapping.
#[wasm_bindgen]
pub struct FrameSet {
    inner: AstFrameSet,
}

impl FrameSet {
    fn frame_view(&self) -> &dyn AstFrame {
        &self.inner
    }

    fn frame_view_mut(&mut self) -> &mut dyn AstFrame {
        &mut self.inner
    }

    fn mapping_view(&self) -> &dyn AstMapping {
        &self.inner
    }

    fn mapping_view_mut(&mut self) -> &mut dyn AstMapping {
        &mut self.inner
    }

    fn attribute_target(&mut self) -> &mut AstFrameSet {
        &mut self.inner
    }

    fn attribute_view(&self) -> &AstFrameSet {
        &self.inner
    }
}

#[wasm_bindgen]
impl FrameSet {
    /// A FrameSet holding a copy of `frame` as its base and current Frame,
    /// or, given a FrameSet, its Frames and Mappings.
    #[wasm_bindgen(constructor)]
    pub fn new(
        #[wasm_bindgen(unchecked_param_type = "FrameLike")] frame: JsValue,
        options: Option<String>,
    ) -> Result<FrameSet, JsValue> {
        Ok(FrameSet {
            inner: objects::frame_set(frame_arg(&frame, "frame")?, self::options(&options))?,
        })
    }
}

attribute_methods!(FrameSet);
frame_methods!(FrameSet);
mapping_methods!(FrameSet);
frameset_methods!(FrameSet);

// ------------------------------------------------------------------------
// FitsChan
// ------------------------------------------------------------------------

/// A table source that calls a JavaScript function.
///
/// What the function throws, or a value it returns that is not a
/// `FitsTable`, `null` or `undefined`, is kept in the shared cell for `read`
/// to throw in place of the library's error.
struct JsTableSource(Function, Rc<RefCell<Option<JsValue>>>);

// SAFETY: wasm32 runs one thread, so the function and the cell are never
// reached from another thread; `TableSource` requires `Send` for the
// library's native targets.
#[cfg(target_arch = "wasm32")]
unsafe impl Send for JsTableSource {}

impl JsTableSource {
    fn failed(&self, thrown: JsValue) -> AstResult<Option<AstFitsTable>> {
        *self.1.borrow_mut() = Some(thrown);
        Err(AstError::new(
            ErrorCode::Inter,
            "the table source function failed",
        ))
    }
}

impl TableSource for JsTableSource {
    fn read_table(
        &mut self,
        extname: &str,
        extver: i32,
        extlevel: i32,
    ) -> AstResult<Option<AstFitsTable>> {
        let returned = match self.0.call3(
            &JsValue::NULL,
            &JsValue::from_str(extname),
            &JsValue::from(extver),
            &JsValue::from(extlevel),
        ) {
            Ok(returned) => returned,
            Err(thrown) => return self.failed(thrown),
        };
        if returned.is_null() || returned.is_undefined() {
            return Ok(None);
        }
        if returned.is_object()
            && Reflect::has(&returned, &JsValue::from_str("then")).unwrap_or(false)
        {
            return self.failed(type_error(
                "the table source returned a Promise; it must return a FitsTable, null or \
                 undefined without waiting"
                    .to_string(),
            ));
        }
        match copy_arg::<FitsTable>(
            &returned,
            "__copy",
            "the table source's result",
            "a FitsTable, null or undefined",
        ) {
            Ok(table) => Ok(Some(table.inner)),
            Err(thrown) => self.failed(thrown),
        }
    }
}

/// FITS header cards, read as AST objects and written from them.
#[wasm_bindgen]
pub struct FitsChan {
    inner: AstFitsChan,
    thrown: Rc<RefCell<Option<JsValue>>>,
}

impl FitsChan {
    fn attribute_target(&mut self) -> &mut AstFitsChan {
        &mut self.inner
    }

    fn attribute_view(&self) -> &AstFitsChan {
        &self.inner
    }
}

#[wasm_bindgen]
impl FitsChan {
    /// An empty FitsChan, with `options` applied as `set` applies them.
    #[wasm_bindgen(constructor)]
    pub fn new(options: Option<String>) -> Result<FitsChan, JsValue> {
        Ok(FitsChan {
            inner: fits::new_fitschan(self::options(&options))?,
            thrown: Rc::new(RefCell::new(None)),
        })
    }

    /// Replaces the cards with `cards`: one string of concatenated
    /// 80-character cards, or an array of one card each.
    #[wasm_bindgen(js_name = putCards)]
    pub fn put_cards(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "string | string[]")] cards: JsValue,
    ) -> Result<(), JsValue> {
        if let Some(text) = cards.as_string() {
            return lib(self.inner.put_cards(&text));
        }
        if !Array::is_array(&cards) {
            return Err(type_error(
                "cards must be a string or an array of strings".to_string(),
            ));
        }
        let cards = Array::from(&cards)
            .iter()
            .enumerate()
            .map(|(i, card)| {
                card.as_string()
                    .ok_or_else(|| type_error(format!("card {} is not a string", i + 1)))
            })
            .collect::<Result<Vec<String>, JsValue>>()?;
        Ok(fits::put_card_array(&mut self.inner, &cards)?)
    }

    /// Stores one card before the current card, or in its place when
    /// `overwrite` is true.
    #[wasm_bindgen(js_name = putFits)]
    pub fn put_fits(&mut self, card: &str, overwrite: Option<bool>) -> Result<(), JsValue> {
        lib(self.inner.put_fits(card, overwrite.unwrap_or(false)))
    }

    /// The next object the cards describe, or `null` if there is none.
    #[wasm_bindgen(unchecked_return_type = "FrameSet | Plot | Plot3D | Frame | Mapping | null")]
    pub fn read(&mut self) -> Result<JsValue, JsValue> {
        let result = fits::read(&mut self.inner);
        if let Some(thrown) = self.thrown.borrow_mut().take() {
            return Err(thrown);
        }
        Ok(result?.map_or(JsValue::NULL, wrapped))
    }

    /// Writes `obj` as cards; the number of objects written, 0 when the
    /// encoding cannot describe it.
    pub fn write(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "FrameLike | MappingLike")] obj: JsValue,
    ) -> Result<usize, JsValue> {
        let object = object_arg(&obj, "obj")?;
        Ok(fits::write(&mut self.inner, &object)?)
    }

    /// The next card, from the current one, that matches `name` (`"%f"` for
    /// any card), or `null`; the card found becomes current, or the one after
    /// it when `inc` is true.
    #[wasm_bindgen(js_name = findFits, unchecked_return_type = "string | null")]
    pub fn find_fits(&mut self, name: &str, inc: bool) -> Result<JsValue, JsValue> {
        Ok(nullable(lib(self.inner.find_fits(name, inc))?))
    }

    /// Whether keyword `name`, or the current card when it is not given, is
    /// present with a value.
    #[wasm_bindgen(js_name = testFits)]
    pub fn test_fits(&mut self, name: Option<String>) -> Result<bool, JsValue> {
        Ok(lib(self.inner.test_fits(name.as_deref()))? == Some(true))
    }

    /// The string value of keyword `name`, or of the current card; `null`
    /// when it is missing or has no value.
    #[wasm_bindgen(js_name = getFitsS, unchecked_return_type = "string | null")]
    pub fn get_fits_s(&mut self, name: Option<String>) -> Result<JsValue, JsValue> {
        Ok(nullable(lib(self.inner.get_fits_s(name.as_deref()))?))
    }

    /// The floating-point value of keyword `name`, or of the current card.
    #[wasm_bindgen(js_name = getFitsF, unchecked_return_type = "number | null")]
    pub fn get_fits_f(&mut self, name: Option<String>) -> Result<JsValue, JsValue> {
        Ok(nullable(lib(self.inner.get_fits_f(name.as_deref()))?))
    }

    /// The integer value of keyword `name`, or of the current card.
    #[wasm_bindgen(js_name = getFitsI, unchecked_return_type = "number | null")]
    pub fn get_fits_i(&mut self, name: Option<String>) -> Result<JsValue, JsValue> {
        Ok(nullable(lib(self.inner.get_fits_i(name.as_deref()))?))
    }

    /// The 64-bit integer value of keyword `name`, or of the current card.
    #[wasm_bindgen(js_name = getFitsK, unchecked_return_type = "bigint | null")]
    pub fn get_fits_k(&mut self, name: Option<String>) -> Result<JsValue, JsValue> {
        Ok(nullable(lib(self.inner.get_fits_k(name.as_deref()))?))
    }

    /// The logical value of keyword `name`, or of the current card.
    #[wasm_bindgen(js_name = getFitsL, unchecked_return_type = "boolean | null")]
    pub fn get_fits_l(&mut self, name: Option<String>) -> Result<JsValue, JsValue> {
        Ok(nullable(lib(self.inner.get_fits_l(name.as_deref()))?))
    }

    /// The complex floating-point value of keyword `name`, or of the
    /// current card, as `[real, imaginary]`.
    #[wasm_bindgen(js_name = getFitsCF, unchecked_return_type = "[number, number] | null")]
    pub fn get_fits_cf(&mut self, name: Option<String>) -> Result<JsValue, JsValue> {
        let value = lib(self.inner.get_fits_cf(name.as_deref()))?;
        Ok(nullable(value.map(|(re, im)| {
            Array::of2(&JsValue::from_f64(re), &JsValue::from_f64(im))
        })))
    }

    /// The CONTINUE string value of keyword `name`, or of the current card.
    #[wasm_bindgen(js_name = getFitsCN, unchecked_return_type = "string | null")]
    pub fn get_fits_cn(&mut self, name: Option<String>) -> Result<JsValue, JsValue> {
        Ok(nullable(lib(self.inner.get_fits_cn(name.as_deref()))?))
    }

    /// Stores a string-valued card, before the current card or in its place
    /// when `overwrite` is true; an empty comment keeps the replaced card's.
    #[wasm_bindgen(js_name = setFitsS)]
    pub fn set_fits_s(
        &mut self,
        name: &str,
        value: &str,
        comment: Option<String>,
        overwrite: Option<bool>,
    ) -> Result<(), JsValue> {
        lib(self
            .inner
            .set_fits_s(name, value, options(&comment), overwrite.unwrap_or(false)))
    }

    /// Stores a floating-point card, as `setFitsS` stores one.
    #[wasm_bindgen(js_name = setFitsF)]
    pub fn set_fits_f(
        &mut self,
        name: &str,
        value: f64,
        comment: Option<String>,
        overwrite: Option<bool>,
    ) -> Result<(), JsValue> {
        lib(self
            .inner
            .set_fits_f(name, value, options(&comment), overwrite.unwrap_or(false)))
    }

    /// Stores an integer card, as `setFitsS` stores one.
    #[wasm_bindgen(js_name = setFitsI)]
    pub fn set_fits_i(
        &mut self,
        name: &str,
        value: f64,
        comment: Option<String>,
        overwrite: Option<bool>,
    ) -> Result<(), JsValue> {
        let value = whole::to_i32(value, "value")?;
        lib(self
            .inner
            .set_fits_i(name, value, options(&comment), overwrite.unwrap_or(false)))
    }

    /// Stores a 64-bit integer card, as `setFitsS` stores one. The value is
    /// a `bigint`, since a `number` holds integers exactly only to 2^53.
    #[wasm_bindgen(js_name = setFitsK)]
    pub fn set_fits_k(
        &mut self,
        name: &str,
        #[wasm_bindgen(unchecked_param_type = "bigint")] value: JsValue,
        comment: Option<String>,
        overwrite: Option<bool>,
    ) -> Result<(), JsValue> {
        let Ok(value) = value.dyn_into::<BigInt>() else {
            return Err(type_error(
                "setFitsK takes its value as a bigint".to_string(),
            ));
        };
        let Ok(value) = i64::try_from(value.clone()) else {
            let text = value.to_string(10).map(String::from).unwrap_or_default();
            return Err(Fault::Range(format!(
                "value {text} is not a whole number from {} to {}",
                i64::MIN,
                i64::MAX
            ))
            .into());
        };
        lib(self
            .inner
            .set_fits_k(name, value, options(&comment), overwrite.unwrap_or(false)))
    }

    /// Stores a logical card, as `setFitsS` stores one.
    #[wasm_bindgen(js_name = setFitsL)]
    pub fn set_fits_l(
        &mut self,
        name: &str,
        value: bool,
        comment: Option<String>,
        overwrite: Option<bool>,
    ) -> Result<(), JsValue> {
        lib(self
            .inner
            .set_fits_l(name, value, options(&comment), overwrite.unwrap_or(false)))
    }

    /// Stores a complex floating-point card, `[real, imaginary]`, as
    /// `setFitsS` stores one.
    #[wasm_bindgen(js_name = setFitsCF)]
    pub fn set_fits_cf(
        &mut self,
        name: &str,
        #[wasm_bindgen(unchecked_param_type = "[number, number]")] value: &[f64],
        comment: Option<String>,
        overwrite: Option<bool>,
    ) -> Result<(), JsValue> {
        let &[re, im] = value else {
            return Err(RangeError::new(&format!(
                "value holds {} numbers, where a complex value is 2: the real and imaginary parts",
                value.len()
            ))
            .into());
        };
        lib(self.inner.set_fits_cf(
            name,
            (re, im),
            options(&comment),
            overwrite.unwrap_or(false),
        ))
    }

    /// Stores a CONTINUE string card, as `setFitsS` stores one.
    #[wasm_bindgen(js_name = setFitsCN)]
    pub fn set_fits_cn(
        &mut self,
        name: &str,
        value: &str,
        comment: Option<String>,
        overwrite: Option<bool>,
    ) -> Result<(), JsValue> {
        lib(self
            .inner
            .set_fits_cn(name, value, options(&comment), overwrite.unwrap_or(false)))
    }

    /// Stores a COMMENT card, before the current card or in its place when
    /// `overwrite` is true.
    #[wasm_bindgen(js_name = setFitsCM)]
    pub fn set_fits_cm(&mut self, comment: &str, overwrite: Option<bool>) -> Result<(), JsValue> {
        lib(self.inner.set_fits_cm(comment, overwrite.unwrap_or(false)))
    }

    /// Stores a card with no value, as `setFitsS` stores one.
    #[wasm_bindgen(js_name = setFitsU)]
    pub fn set_fits_u(
        &mut self,
        name: &str,
        comment: Option<String>,
        overwrite: Option<bool>,
    ) -> Result<(), JsValue> {
        lib(self
            .inner
            .set_fits_u(name, options(&comment), overwrite.unwrap_or(false)))
    }

    /// Deletes the current card.
    #[wasm_bindgen(js_name = delFits)]
    pub fn del_fits(&mut self) -> Result<(), JsValue> {
        lib(self.inner.del_fits())
    }

    /// Deletes every card that describes a WCS.
    #[wasm_bindgen(js_name = purgeWCS)]
    pub fn purge_wcs(&mut self) -> Result<(), JsValue> {
        lib(self.inner.purge_wcs())
    }

    /// Keeps the current card when a read would otherwise delete it.
    #[wasm_bindgen(js_name = retainFits)]
    pub fn retain_fits(&mut self) -> Result<(), JsValue> {
        lib(self.inner.retain_fits())
    }

    /// Every card, leaving the current card where it was.
    pub fn cards(&mut self) -> Result<Vec<String>, JsValue> {
        Ok(fits::cards(&mut self.inner)?)
    }

    /// The warnings of the most recent read or write, in order.
    pub fn warnings(&self) -> Vec<String> {
        self.inner.warning_texts().to_vec()
    }

    /// Stores a copy of `table` as the table of extension `extname`.
    #[wasm_bindgen(js_name = putTable)]
    pub fn put_table(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "FitsTable")] table: JsValue,
        extname: &str,
    ) -> Result<(), JsValue> {
        let table = copy_arg::<FitsTable>(&table, "__copy", "table", "a FitsTable")?;
        lib(self.inner.put_table(&table.inner, extname))
    }

    /// Stores a copy of each table, under its key's extension name.
    #[wasm_bindgen(js_name = putTables)]
    pub fn put_tables(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Record<string, FitsTable>")] tables: JsValue,
    ) -> Result<(), JsValue> {
        if !tables.is_object() {
            return Err(type_error(
                "tables must be an object whose values are FitsTables".to_string(),
            ));
        }
        let mut copies = Vec::new();
        for entry in Object::entries(tables.unchecked_ref()).iter() {
            let entry: Array = entry.into();
            let name = entry.get(0).as_string().unwrap_or_default();
            let param = format!("tables[\"{name}\"]");
            let table = copy_arg::<FitsTable>(&entry.get(1), "__copy", &param, "a FitsTable")?;
            copies.push((name, table.inner));
        }
        let tables: Vec<(String, &AstFitsTable)> = copies
            .iter()
            .map(|(name, table)| (name.clone(), table))
            .collect();
        let keymap = fits::tables_to_keymap(&tables)?;
        lib(self.inner.put_tables(&keymap))
    }

    /// Copies of the stored tables, keyed by extension name.
    #[wasm_bindgen(js_name = getTables, unchecked_return_type = "Record<string, FitsTable>")]
    pub fn get_tables(&self) -> Result<JsValue, JsValue> {
        let object = Object::new();
        for (name, inner) in fits::tables_from_keymap(self.inner.get_tables())? {
            Reflect::set(
                &object,
                &JsValue::from_str(&name),
                &FitsTable { inner }.into(),
            )?;
        }
        Ok(object.into())
    }

    /// The function `read` calls for the table a `-TAB` axis needs; `TabOK`
    /// must be positive for such axes to be read.
    #[wasm_bindgen(js_name = setTableSource)]
    pub fn set_table_source(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "TableSource")] source: Function,
    ) {
        self.inner
            .set_table_source(JsTableSource(source, Rc::clone(&self.thrown)));
    }

    /// Removes the table source function.
    #[wasm_bindgen(js_name = clearTableSource)]
    pub fn clear_table_source(&mut self) {
        self.inner.clear_table_source();
    }

    /// The AST class name, `"FitsChan"`.
    #[wasm_bindgen(getter = class)]
    pub fn class_name(&self) -> String {
        "FitsChan".to_string()
    }

    #[wasm_bindgen(js_name = "__copy", skip_typescript)]
    pub fn copy(&self) -> FitsChan {
        FitsChan {
            inner: self.inner.clone(),
            thrown: Rc::new(RefCell::new(None)),
        }
    }
}

attribute_methods!(FitsChan);

// ------------------------------------------------------------------------
// FitsTable
// ------------------------------------------------------------------------

/// A FITS binary table, for the `-TAB` axes of a FitsChan.
#[wasm_bindgen]
pub struct FitsTable {
    inner: AstFitsTable,
}

#[wasm_bindgen]
impl FitsTable {
    /// An empty table, or one with the columns and parameters a copy of
    /// `header` describes.
    #[wasm_bindgen(constructor)]
    pub fn new(
        #[wasm_bindgen(unchecked_optional_param_type = "FitsChan")] header: JsValue,
    ) -> Result<FitsTable, JsValue> {
        let mut header = if header.is_undefined() {
            None
        } else {
            Some(copy_arg::<FitsChan>(
                &header,
                "__copy",
                "header",
                "a FitsChan",
            )?)
        };
        Ok(FitsTable {
            inner: fits::new_table(header.as_mut().map(|h| &mut h.inner))?,
        })
    }

    /// Adds a column of `type`, each cell an array of `dims` (a scalar when
    /// it is not given), in `unit`.
    #[wasm_bindgen(js_name = addColumn)]
    pub fn add_column(
        &mut self,
        name: &str,
        #[wasm_bindgen(js_name = "type", unchecked_param_type = "ColumnType")] column_type: &str,
        #[wasm_bindgen(unchecked_optional_param_type = "ArrayLike<number>")] dims: Option<Vec<f64>>,
        #[wasm_bindgen(unchecked_optional_param_type = "string")] unit: Option<String>,
    ) -> Result<(), JsValue> {
        let ty = fits::column_type(column_type)?;
        let dims = whole::to_usizes(&dims.unwrap_or_default(), "dims")?;
        lib(self.inner.add_column(name, ty, &dims, options(&unit)))
    }

    /// Stores `data` in column `name`, one cell per row from the first; the
    /// array's type must be the column's.
    #[wasm_bindgen(js_name = putColumnData)]
    pub fn put_column_data(
        &mut self,
        name: &str,
        #[wasm_bindgen(unchecked_param_type = "ColumnData")] data: JsValue,
    ) -> Result<(), JsValue> {
        let data = if let Some(a) = data.dyn_ref::<Float64Array>() {
            ColumnData::Double(a.to_vec())
        } else if let Some(a) = data.dyn_ref::<Float32Array>() {
            ColumnData::Float(a.to_vec())
        } else if let Some(a) = data.dyn_ref::<Int32Array>() {
            ColumnData::Int(a.to_vec())
        } else if let Some(a) = data.dyn_ref::<Int16Array>() {
            ColumnData::SInt(a.to_vec())
        } else if let Some(a) = data.dyn_ref::<Uint8Array>() {
            ColumnData::Byte(a.to_vec())
        } else if let Some(a) = data.dyn_ref::<BigInt64Array>() {
            ColumnData::KInt(a.to_vec())
        } else if Array::is_array(&data) {
            let strings = Array::from(&data)
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    s.as_string().ok_or_else(|| {
                        type_error(format!("element {} of data is not a string", i + 1))
                    })
                })
                .collect::<Result<Vec<String>, JsValue>>()?;
            fits::column_from_strings(&strings)?
        } else {
            return Err(type_error(
                "data must be a Float64Array, Float32Array, Int32Array, Int16Array, Uint8Array, \
                 BigInt64Array or an array of strings"
                    .to_string(),
            ));
        };
        lib(self.inner.put_column_data(name, &data))
    }

    /// The data of column `name`, every row, a null float as NaN.
    #[wasm_bindgen(js_name = getColumnData, unchecked_return_type = "ColumnData")]
    pub fn get_column_data(&self, name: &str) -> Result<JsValue, JsValue> {
        Ok(match fits::column_data(&self.inner, name)? {
            ColumnData::Double(v) => Float64Array::from(&v[..]).into(),
            ColumnData::Float(v) => Float32Array::from(&v[..]).into(),
            ColumnData::Int(v) => Int32Array::from(&v[..]).into(),
            ColumnData::SInt(v) => Int16Array::from(&v[..]).into(),
            ColumnData::Byte(v) => Uint8Array::from(&v[..]).into(),
            ColumnData::KInt(v) => BigInt64Array::from(&v[..]).into(),
            ColumnData::String { values, .. } => fits::column_strings(&values)
                .into_iter()
                .map(JsValue::from)
                .collect::<Array>()
                .into(),
        })
    }

    /// The names of the columns, in order.
    #[wasm_bindgen(js_name = columnNames)]
    pub fn column_names(&self) -> Vec<String> {
        fits::column_names(&self.inner)
    }

    /// The number of rows.
    #[wasm_bindgen(getter)]
    pub fn nrow(&self) -> usize {
        self.inner.as_table().nrow()
    }

    /// The number of columns.
    #[wasm_bindgen(getter)]
    pub fn ncolumn(&self) -> usize {
        self.inner.as_table().ncolumn()
    }

    /// Removes column `name`.
    #[wasm_bindgen(js_name = removeColumn)]
    pub fn remove_column(&mut self, name: &str) -> Result<(), JsValue> {
        lib(self.inner.remove_column(name))
    }

    /// The AST class name, `"FitsTable"`.
    #[wasm_bindgen(getter = class)]
    pub fn class_name(&self) -> String {
        "FitsTable".to_string()
    }

    #[wasm_bindgen(js_name = "__copy", skip_typescript)]
    pub fn copy(&self) -> FitsTable {
        FitsTable {
            inner: self.inner.clone(),
        }
    }
}

// ------------------------------------------------------------------------
// Module functions
// ------------------------------------------------------------------------

/// The version of AST this library ports, as it reports it: `"ast 9.7.0"`.
#[wasm_bindgen(js_name = astVersion)]
pub fn ast_version() -> String {
    PACKAGE_STRING.to_string()
}

/// The object Native text, as AST's Native channel writes it, describes.
#[wasm_bindgen(
    js_name = fromNative,
    unchecked_return_type = "FrameSet | Plot | Plot3D | Frame | Mapping"
)]
pub fn from_native(text: &str) -> Result<JsValue, JsValue> {
    Ok(wrapped(objects::from_native(text)?))
}

/// `obj` as Native text, written as AST's Native channel writes it.
#[wasm_bindgen(js_name = toNative)]
pub fn to_native(
    #[wasm_bindgen(unchecked_param_type = "FrameLike | MappingLike")] obj: JsValue,
    #[wasm_bindgen(unchecked_optional_param_type = "NativeOptions")] options: JsValue,
) -> Result<String, JsValue> {
    let object = object_arg(&obj, "obj")?;
    let (comment, full) = native_options(&options)?;
    Ok(objects::to_native(&object, comment, full)?)
}

/// The `comment` and `full` of `toNative`'s options, each `None` when not
/// given.
fn native_options(options: &JsValue) -> Result<(Option<bool>, Option<i32>), JsValue> {
    if options.is_undefined() {
        return Ok((None, None));
    }
    if !options.is_object() {
        return Err(type_error("options must be an object".to_string()));
    }
    let comment = Reflect::get(options, &JsValue::from_str("comment"))?;
    let comment = if comment.is_undefined() {
        None
    } else {
        Some(
            comment
                .as_bool()
                .ok_or_else(|| type_error("options.comment must be a boolean".to_string()))?,
        )
    };
    let full = Reflect::get(options, &JsValue::from_str("full"))?;
    let full = if full.is_undefined() {
        None
    } else {
        let x = full
            .as_f64()
            .ok_or_else(|| type_error("options.full must be a number".to_string()))?;
        Some(whole::to_i32(x, "options.full")?)
    };
    Ok((comment, full))
}

// Drawing: the graphics backends and the classes that draw through them. A
// child module, declared after the macros, so that it reaches this module's
// helpers and macros.
mod plot;
