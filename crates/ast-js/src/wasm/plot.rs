// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Drawing: a JavaScript object called as a Plot's graphics backend.

#![expect(dead_code, reason = "nothing draws through a JavaScript backend yet")]

use std::cell::RefCell;
use std::rc::Rc;

use js_sys::{Array, Float32Array, Float64Array, Function, Reflect};
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::grf::{Grf, GrfAttr, GrfCap, GrfPrimitive, Justification, TextBox};
use wasm_bindgen::prelude::*;

use super::type_error;
use crate::Fault;
use crate::grf::{attr_name, cap_name, just_code, pair, prim_name, text_box};

/// The methods a 2-D graphics backend must have.
const GRF_METHODS: [&str; 8] = [
    "line",
    "mark",
    "text",
    "textExtent",
    "charHeight",
    "scales",
    "attr",
    "cap",
];

/// The method `name` of `object`, if it has a function by that name.
fn method(object: &JsValue, name: &str) -> Option<Function> {
    Reflect::get(object, &JsValue::from_str(name))
        .ok()?
        .dyn_into::<Function>()
        .ok()
}

/// A `TypeError` naming the first of `names` that `object`, described as
/// `what`, has no method for.
fn check_methods(object: &JsValue, what: &str, names: &[&str]) -> Result<(), JsValue> {
    if !object.is_object() {
        return Err(type_error(format!(
            "{what} must be an object with the methods {}",
            names.join(", ")
        )));
    }
    match names.iter().find(|name| method(object, name).is_none()) {
        Some(name) => Err(type_error(format!("{what} has no method {name}"))),
        None => Ok(()),
    }
}

/// The numbers an array, a `Float64Array` or a `Float32Array` holds, or
/// `None` for any other value or an array holding anything but numbers.
fn numbers(value: &JsValue) -> Option<Vec<f64>> {
    if let Some(array) = value.dyn_ref::<Array>() {
        return array.iter().map(|v| v.as_f64()).collect();
    }
    if let Some(array) = value.dyn_ref::<Float64Array>() {
        return Some(array.to_vec());
    }
    value
        .dyn_ref::<Float32Array>()
        .map(|array| array.to_vec().into_iter().map(f64::from).collect())
}

/// Points as a new `Float32Array`.
fn points(values: &[f32]) -> JsValue {
    Float32Array::from(values).into()
}

/// A JavaScript object called as a Plot's graphics backend: one call per
/// method, with the object as `this`.
///
/// What a method throws, or a `TypeError` for a value it returns of the
/// wrong shape, is kept in the shared cell, the first only, for the drawing
/// method to throw once the library returns; the library is given an
/// internal error, which stops the drawing as a Rust backend's error does.
pub(super) struct JsGrf {
    object: JsValue,
    thrown: Rc<RefCell<Option<JsValue>>>,
}

impl JsGrf {
    /// The backend `object`, which must have every required method; the
    /// first missing is a `TypeError` naming it.
    pub(super) fn new(
        object: &JsValue,
        thrown: Rc<RefCell<Option<JsValue>>>,
    ) -> Result<JsGrf, JsValue> {
        check_methods(object, "grf", &GRF_METHODS)?;
        Ok(JsGrf {
            object: object.clone(),
            thrown,
        })
    }

    /// Keep `value` to be thrown, unless something is kept already, and
    /// give the library its error.
    fn fail(&self, value: JsValue) -> AstError {
        let mut thrown = self.thrown.borrow_mut();
        if thrown.is_none() {
            *thrown = Some(value);
        }
        AstError::new(ErrorCode::Inter, "the graphics backend failed")
    }

    /// The library's error for a returned value of the wrong shape.
    fn wrong_shape(&self, fault: Fault) -> AstError {
        match fault {
            Fault::Type(message) => self.fail(type_error(message)),
            other => self.fail(super::throw(other)),
        }
    }

    /// Call the method `name` with `args`.
    fn call(&self, name: &str, args: &[JsValue]) -> AstResult<JsValue> {
        let Some(function) = method(&self.object, name) else {
            return Err(self.fail(type_error(format!("grf has no method {name}"))));
        };
        let args: Array = args.iter().collect();
        function
            .apply(&self.object, &args)
            .map_err(|thrown| self.fail(thrown))
    }

    /// Call the method `name` with `args` if the object has it.
    fn call_optional(&self, name: &str, args: &[JsValue]) -> AstResult<()> {
        if method(&self.object, name).is_some() {
            self.call(name, args)?;
        }
        Ok(())
    }

    /// Call the method `name`, which returns two numbers.
    fn call_pair(&self, name: &str) -> AstResult<[f32; 2]> {
        let returned = self.call(name, &[])?;
        let values = numbers(&returned).unwrap_or_default();
        pair(&values, name).map_err(|fault| self.wrong_shape(fault))
    }

    /// The arguments of `text` and `textExtent`.
    fn text_args(text: &str, x: f32, y: f32, just: Justification, up: [f32; 2]) -> [JsValue; 6] {
        [
            JsValue::from_str(text),
            JsValue::from(f64::from(x)),
            JsValue::from(f64::from(y)),
            JsValue::from(just_code(just)),
            JsValue::from(f64::from(up[0])),
            JsValue::from(f64::from(up[1])),
        ]
    }
}

impl Grf for JsGrf {
    fn line(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        self.call("line", &[points(x), points(y)])?;
        Ok(())
    }

    fn mark(&mut self, x: &[f32], y: &[f32], marker: i32) -> AstResult<()> {
        self.call("mark", &[points(x), points(y), JsValue::from(marker)])?;
        Ok(())
    }

    fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        just: Justification,
        up: [f32; 2],
    ) -> AstResult<()> {
        self.call("text", &Self::text_args(text, x, y, just, up))?;
        Ok(())
    }

    fn text_extent(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        just: Justification,
        up: [f32; 2],
    ) -> AstResult<TextBox> {
        let returned = self.call("textExtent", &Self::text_args(text, x, y, just, up))?;
        let corners = |key: &str| {
            Reflect::get(&returned, &JsValue::from_str(key))
                .ok()
                .and_then(|value| numbers(&value))
                .unwrap_or_default()
        };
        text_box(&corners("x"), &corners("y")).map_err(|fault| self.wrong_shape(fault))
    }

    fn char_height(&mut self) -> AstResult<[f32; 2]> {
        self.call_pair("charHeight")
    }

    fn scales(&mut self) -> AstResult<[f32; 2]> {
        self.call_pair("scales")
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        let value = value.map_or(JsValue::UNDEFINED, JsValue::from);
        let returned = self.call(
            "attr",
            &[
                JsValue::from_str(attr_name(attr)),
                value,
                JsValue::from_str(prim_name(prim)),
            ],
        )?;
        returned.as_f64().ok_or_else(|| {
            self.fail(type_error(
                "attr must return a number, the value before the call".to_string(),
            ))
        })
    }

    fn cap(&mut self, cap: GrfCap, value: i32) -> bool {
        let Ok(returned) = self.call(
            "cap",
            &[JsValue::from_str(cap_name(cap)), JsValue::from(value)],
        ) else {
            return false;
        };
        returned.as_bool().unwrap_or_else(|| {
            self.fail(type_error("cap must return a boolean".to_string()));
            false
        })
    }

    fn fill_polygon(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        self.call_optional("fillPolygon", &[points(x), points(y)])
    }

    fn begin_buffer(&mut self) -> AstResult<()> {
        self.call_optional("beginBuffer", &[])
    }

    fn end_buffer(&mut self) -> AstResult<()> {
        self.call_optional("endBuffer", &[])
    }

    fn flush(&mut self) -> AstResult<()> {
        self.call_optional("flush", &[])
    }
}
