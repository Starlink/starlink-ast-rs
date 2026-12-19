// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Drawing: Plot, the SVG backend, and a JavaScript object called as a
//! graphics backend.
//!
//! The shared method macros of the parent module are expanded here, so this
//! module takes in all of the parent's names.

use starlink_ast::grf::{
    Grf, Grf3d, GrfAttr, GrfCap, GrfPrimitive, Justification, SvgGrf as AstSvgGrf, TextBox,
    TextBox3d,
};
use starlink_ast::plot::{Draw, Plot as AstPlot};
use starlink_ast::plot3d::{Draw3d, Plot3D as AstPlot3D};

use super::*;
use crate::grf::{attr_name, cap_name, just_code, pair, prim_name, text_box, text_box3d};

#[wasm_bindgen(typescript_custom_section)]
const PLOT_TYPES: &'static str = r#"
/**
 * The justification of text as the C library writes it: one of M (bottom),
 * B (baseline), C (centre) or T (top), then one of L (left), C (centre) or
 * R (right), such as "CC" or "BL".
 */
export type Justification = string;
/** A graphics attribute a backend keeps for each primitive. */
export type GrfAttr = "style" | "width" | "size" | "font" | "colour";
/** What a graphics attribute applies to. */
export type GrfPrimitive = "text" | "line" | "mark";
/** A capability a Plot asks a backend about; more may come, so answer false to any other. */
export type GrfCap = "escapes" | "mjust" | "scales" | "unicode";
/**
 * The corners of the box text occupies, in graphics coordinates: the bottom
 * left corner of the text first, then bottom right, top right and top left,
 * as the text reads.
 */
export interface TextBox {
  x: [number, number, number, number];
  y: [number, number, number, number];
}
/**
 * A 2-D graphics backend: what a Plot draws through, called with the backend
 * as `this`. Coordinates are graphics coordinates, single precision.
 */
export interface Grf {
  /** Draws a polyline through the points. */
  line(x: Float32Array, y: Float32Array): void;
  /** Draws a marker of the backend's type `type` at each point. */
  mark(x: Float32Array, y: Float32Array, type: number): void;
  /**
   * Draws `text` with its reference point at (x, y), justified there by
   * `just`, reading at right angles to the up vector (upx, upy). The up
   * vector is a direction read on the page, never rescaled.
   */
  text(text: string, x: number, y: number, just: Justification, upx: number, upy: number): void;
  /** The box `text` would occupy, drawn as `text` would draw it. */
  textExtent(text: string, x: number, y: number, just: Justification, upx: number, upy: number): TextBox;
  /** The height of a character: as a distance along x, then along y. */
  charHeight(): [number, number];
  /** The size of a unit of x and of y on the page; asked only when `cap("scales")` is true. */
  scales(): [number, number];
  /** The value of a graphics attribute before the call; sets it unless `value` is undefined. */
  attr(attr: GrfAttr, value: number | undefined, prim: GrfPrimitive): number;
  /** Whether the backend has a capability. */
  cap(cap: GrfCap, value: number): boolean;
  /** Fills the polygon with the points as its vertices. */
  fillPolygon?(x: Float32Array, y: Float32Array): void;
  /** Starts holding back what is drawn. */
  beginBuffer?(): void;
  /** Draws what has been held back. */
  endBuffer?(): void;
  /** Makes everything drawn so far visible. */
  flush?(): void;
}
/**
 * The box 3-D text occupies, in graphics coordinates: its corners as
 * `TextBox`'s are, and the left end of its baseline.
 */
export interface TextBox3D {
  x: [number, number, number, number];
  y: [number, number, number, number];
  z: [number, number, number, number];
  baseline: [number, number, number];
}
/**
 * A 3-D graphics backend: what a Plot3D draws through, called with the
 * backend as `this`. Coordinates are 3-D graphics coordinates, single
 * precision, the same units on every axis. Text and markers lie in a plane:
 * `norm` is its normal, pointing to the side the text is read from, and the
 * text's up direction is the projection of `up` onto it, its baseline along
 * up × norm.
 */
export interface Grf3D {
  /** Draws a polyline through the points. */
  line(x: Float32Array, y: Float32Array, z: Float32Array): void;
  /** Draws a marker of the backend's type `type` at each point, in the plane normal to `norm`. */
  mark(x: Float32Array, y: Float32Array, z: Float32Array, type: number, norm: [number, number, number]): void;
  /** Draws `text` with its reference point at `ref`, justified there by `just`. */
  text(text: string, ref: [number, number, number], just: Justification, up: [number, number, number], norm: [number, number, number]): void;
  /** The box `text` would occupy, drawn as `text` would draw it. */
  textExtent(text: string, ref: [number, number, number], just: Justification, up: [number, number, number], norm: [number, number, number]): TextBox3D;
  /** The height of text in graphics coordinates. */
  charHeight(): number;
  /** The value of a graphics attribute before the call; sets it unless `value` is undefined. */
  attr(attr: GrfAttr, value: number | undefined, prim: GrfPrimitive): number;
  /** Whether the backend has a capability. */
  cap(cap: GrfCap, value: number): boolean;
  /** Makes everything drawn so far visible. */
  flush?(): void;
}
/** The options of an SvgGrf; each not given is its default. */
export interface SvgOptions {
  /** The width of the image in pixels; graphics x from 0 to 1 spans it. 720 unless given. */
  width?: number;
  /** The height of the image in pixels; graphics y from 0 to 1 spans it, upwards. 540 unless given. */
  height?: number;
  /** Whether each text's box is filled with the background before the text is drawn. True unless given. */
  eraseUnderText?: boolean;
  /**
   * Whether graphics coordinates 0 to 1 span the largest square centred in
   * a margin of four character heights, as PGPLOT draws after
   * `PGWNAD(0, 1, 0, 1)`, with text in Helvetica measured by its widths.
   * False unless given.
   */
  equalAspect?: boolean;
  /** Whether a Plot may hand the backend any Unicode character, such as the minus sign U+2212. False unless given. */
  unicode?: boolean;
}
/** The box enclosing what a Plot's last drawing method drew, in graphics coordinates. */
export interface BoundingBox {
  lbnd: [number, number];
  ubnd: [number, number];
}
"#;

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
fn js_numbers(value: &JsValue) -> Option<Vec<f64>> {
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
fn f32_array(values: &[f32]) -> JsValue {
    Float32Array::from(values).into()
}

/// A JavaScript object called as a graphics backend: one call per method,
/// with the object as `this`.
///
/// What a method throws, or a `TypeError` for a value it returns of the
/// wrong shape, is kept in the shared cell, the first only, for the drawing
/// method to throw once the library returns; the library is given an
/// internal error, which stops the drawing as a Rust backend's error does.
struct JsBackend {
    object: JsValue,
    thrown: Rc<RefCell<Option<JsValue>>>,
}

impl JsBackend {
    /// The backend `object`, which must have each of `methods`; the first
    /// missing is a `TypeError` naming it.
    fn new(
        object: &JsValue,
        thrown: Rc<RefCell<Option<JsValue>>>,
        methods: &[&str],
    ) -> Result<JsBackend, JsValue> {
        check_methods(object, "grf", methods)?;
        Ok(JsBackend {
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
            other => self.fail(throw(other)),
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

    /// The numbers the property `key` of `value` holds, or none.
    fn property_numbers(value: &JsValue, key: &str) -> Vec<f64> {
        Reflect::get(value, &JsValue::from_str(key))
            .ok()
            .and_then(|value| js_numbers(&value))
            .unwrap_or_default()
    }

    /// The `attr` method, the same in two and three dimensions.
    fn attr(&self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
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

    /// The `cap` method, the same in two and three dimensions: what it
    /// throws is kept, and the library told the backend lacks the
    /// capability, since `cap` cannot fail.
    fn cap(&self, cap: GrfCap, value: i32) -> bool {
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
}

/// A JavaScript object called as a Plot's graphics backend, the `Grf`
/// interface.
pub(super) struct JsGrf(JsBackend);

impl JsGrf {
    /// The backend `object`, which must have every required method of `Grf`.
    pub(super) fn new(
        object: &JsValue,
        thrown: Rc<RefCell<Option<JsValue>>>,
    ) -> Result<JsGrf, JsValue> {
        Ok(JsGrf(JsBackend::new(object, thrown, &GRF_METHODS)?))
    }

    /// Call the method `name`, which returns two numbers.
    fn call_pair(&self, name: &str) -> AstResult<[f32; 2]> {
        let returned = self.0.call(name, &[])?;
        let values = js_numbers(&returned).unwrap_or_default();
        pair(&values, name).map_err(|fault| self.0.wrong_shape(fault))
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
        self.0.call("line", &[f32_array(x), f32_array(y)])?;
        Ok(())
    }

    fn mark(&mut self, x: &[f32], y: &[f32], marker: i32) -> AstResult<()> {
        self.0
            .call("mark", &[f32_array(x), f32_array(y), JsValue::from(marker)])?;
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
        self.0
            .call("text", &Self::text_args(text, x, y, just, up))?;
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
        let returned = self
            .0
            .call("textExtent", &Self::text_args(text, x, y, just, up))?;
        text_box(
            &JsBackend::property_numbers(&returned, "x"),
            &JsBackend::property_numbers(&returned, "y"),
        )
        .map_err(|fault| self.0.wrong_shape(fault))
    }

    fn char_height(&mut self) -> AstResult<[f32; 2]> {
        self.call_pair("charHeight")
    }

    fn scales(&mut self) -> AstResult<[f32; 2]> {
        self.call_pair("scales")
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        self.0.attr(attr, value, prim)
    }

    fn cap(&mut self, cap: GrfCap, value: i32) -> bool {
        self.0.cap(cap, value)
    }

    fn fill_polygon(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        self.0
            .call_optional("fillPolygon", &[f32_array(x), f32_array(y)])
    }

    fn begin_buffer(&mut self) -> AstResult<()> {
        self.0.call_optional("beginBuffer", &[])
    }

    fn end_buffer(&mut self) -> AstResult<()> {
        self.0.call_optional("endBuffer", &[])
    }

    fn flush(&mut self) -> AstResult<()> {
        self.0.call_optional("flush", &[])
    }
}

/// The methods a 3-D graphics backend must have.
const GRF3D_METHODS: [&str; 7] = [
    "line",
    "mark",
    "text",
    "textExtent",
    "charHeight",
    "attr",
    "cap",
];

/// Three numbers as a new array.
fn triple(values: [f32; 3]) -> JsValue {
    values
        .iter()
        .map(|&v| JsValue::from(f64::from(v)))
        .collect::<Array>()
        .into()
}

/// A JavaScript object called as a Plot3D's graphics backend, the `Grf3D`
/// interface.
pub(super) struct JsGrf3d(JsBackend);

impl JsGrf3d {
    /// The backend `object`, which must have every required method of
    /// `Grf3D`.
    pub(super) fn new(
        object: &JsValue,
        thrown: Rc<RefCell<Option<JsValue>>>,
    ) -> Result<JsGrf3d, JsValue> {
        Ok(JsGrf3d(JsBackend::new(object, thrown, &GRF3D_METHODS)?))
    }

    /// The arguments of `text` and `textExtent`.
    fn text_args(
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> [JsValue; 5] {
        [
            JsValue::from_str(text),
            triple(reference),
            JsValue::from(just_code(just)),
            triple(up),
            triple(norm),
        ]
    }
}

impl Grf3d for JsGrf3d {
    fn line(&mut self, x: &[f32], y: &[f32], z: &[f32]) -> AstResult<()> {
        self.0
            .call("line", &[f32_array(x), f32_array(y), f32_array(z)])?;
        Ok(())
    }

    fn mark(
        &mut self,
        x: &[f32],
        y: &[f32],
        z: &[f32],
        marker: i32,
        norm: [f32; 3],
    ) -> AstResult<()> {
        self.0.call(
            "mark",
            &[
                f32_array(x),
                f32_array(y),
                f32_array(z),
                JsValue::from(marker),
                triple(norm),
            ],
        )?;
        Ok(())
    }

    fn text(
        &mut self,
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> AstResult<()> {
        self.0
            .call("text", &Self::text_args(text, reference, just, up, norm))?;
        Ok(())
    }

    fn text_extent(
        &mut self,
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> AstResult<TextBox3d> {
        let returned = self.0.call(
            "textExtent",
            &Self::text_args(text, reference, just, up, norm),
        )?;
        text_box3d(
            &JsBackend::property_numbers(&returned, "x"),
            &JsBackend::property_numbers(&returned, "y"),
            &JsBackend::property_numbers(&returned, "z"),
            &JsBackend::property_numbers(&returned, "baseline"),
        )
        .map_err(|fault| self.0.wrong_shape(fault))
    }

    fn char_height(&mut self) -> AstResult<f32> {
        let returned = self.0.call("charHeight", &[])?;
        match returned.as_f64() {
            Some(height) => Ok(height as f32),
            None => Err(self.0.fail(type_error(
                "charHeight must return a number, the height of text in world coordinates"
                    .to_string(),
            ))),
        }
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        self.0.attr(attr, value, prim)
    }

    fn cap(&mut self, cap: GrfCap, value: i32) -> bool {
        self.0.cap(cap, value)
    }

    fn flush(&mut self) -> AstResult<()> {
        self.0.call_optional("flush", &[])
    }
}

// ------------------------------------------------------------------------
// SvgGrf
// ------------------------------------------------------------------------

/// The state of an `SvgGrf`, shared with the handles a drawing method takes:
/// `None` once it is finished.
type SvgState = Rc<RefCell<Option<AstSvgGrf<Vec<u8>>>>>;

/// A backend that draws to an SVG document, for a Plot's drawing methods; a
/// Plot draws through it directly, with no call into JavaScript.
#[wasm_bindgen]
pub struct SvgGrf {
    state: SvgState,
}

/// A handle on an `SvgGrf`'s state, which a drawing method takes from the
/// SvgGrf's hidden `__svgGrf` method.
#[wasm_bindgen(skip_typescript)]
pub struct SvgGrfHandle {
    state: SvgState,
}

/// The error for an `SvgGrf` used after `finish`.
fn finished() -> JsValue {
    type_error("this SvgGrf has been finished: it draws nothing after finish()".to_string())
}

/// The value of `options`' property `name`, if it is not undefined.
fn property(options: &JsValue, name: &str) -> Result<Option<JsValue>, JsValue> {
    let value = Reflect::get(options, &JsValue::from_str(name))?;
    Ok((!value.is_undefined()).then_some(value))
}

/// The SVG options `options` gives: an object of `SvgOptions`, or undefined
/// for the defaults.
fn svg_options_arg(options: &JsValue) -> Result<starlink_ast::grf::SvgOptions, JsValue> {
    if options.is_undefined() {
        return Ok(crate::plot::svg_options(None, None, None, None, None)?);
    }
    if !options.is_object() {
        return Err(type_error("options must be an object".to_string()));
    }
    let number = |name: &str| -> Result<Option<f64>, JsValue> {
        property(options, name)?
            .map(|v| {
                v.as_f64()
                    .ok_or_else(|| type_error(format!("options.{name} must be a number")))
            })
            .transpose()
    };
    let boolean = |name: &str| -> Result<Option<bool>, JsValue> {
        property(options, name)?
            .map(|v| {
                v.as_bool()
                    .ok_or_else(|| type_error(format!("options.{name} must be a boolean")))
            })
            .transpose()
    };
    Ok(crate::plot::svg_options(
        number("width")?,
        number("height")?,
        boolean("eraseUnderText")?,
        boolean("equalAspect")?,
        boolean("unicode")?,
    )?)
}

#[wasm_bindgen]
impl SvgGrf {
    /// A backend drawing an image of `options.width` by `options.height`
    /// pixels, 720 by 540 unless given.
    #[wasm_bindgen(constructor)]
    pub fn new(
        #[wasm_bindgen(unchecked_optional_param_type = "SvgOptions")] options: JsValue,
    ) -> Result<SvgGrf, JsValue> {
        let options = svg_options_arg(&options)?;
        Ok(SvgGrf {
            state: Rc::new(RefCell::new(Some(lib(AstSvgGrf::new(
                Vec::new(),
                options,
            ))?))),
        })
    }

    /// The SVG document of everything drawn; the SvgGrf is spent, and any
    /// further use throws.
    pub fn finish(&mut self) -> Result<String, JsValue> {
        let svg = self.state.borrow_mut().take().ok_or_else(finished)?;
        let bytes = lib(svg.finish())?;
        String::from_utf8(bytes).map_err(|_| {
            throw(Fault::Ast(AstError::new(
                ErrorCode::Inter,
                "the SVG document is not UTF-8",
            )))
        })
    }

    #[wasm_bindgen(js_name = "__svgGrf", skip_typescript)]
    pub fn handle(&self) -> SvgGrfHandle {
        SvgGrfHandle {
            state: Rc::clone(&self.state),
        }
    }
}

/// Draw with `grf`: an `SvgGrf` directly, any other object called as a
/// JavaScript backend. What a JavaScript backend threw, or a `TypeError` for
/// a value it returned, is thrown in place of the library's error.
fn with_grf<T>(
    grf: &JsValue,
    draw: impl FnOnce(&mut dyn Grf) -> AstResult<T>,
) -> Result<T, JsValue> {
    if has_method(grf, "__svgGrf") {
        let handle = copy_arg::<SvgGrfHandle>(grf, "__svgGrf", "grf", "a Grf or an SvgGrf")?;
        let mut state = handle.state.borrow_mut();
        let svg = state.as_mut().ok_or_else(finished)?;
        return lib(draw(svg));
    }
    let thrown = Rc::new(RefCell::new(None));
    let mut backend = JsGrf::new(grf, Rc::clone(&thrown))?;
    let result = draw(&mut backend);
    if let Some(value) = thrown.borrow_mut().take() {
        return Err(value);
    }
    lib(result)
}

// ------------------------------------------------------------------------
// Plot
// ------------------------------------------------------------------------

/// A FrameSet that draws: coordinate grids, curves, markers and text in the
/// coordinates of its current Frame, through the backend each drawing method
/// is given. Its base Frame is the graphics coordinates.
#[wasm_bindgen]
pub struct Plot {
    pub(super) inner: AstPlot,
}

impl Plot {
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

    fn attribute_target(&mut self) -> &mut AstPlot {
        &mut self.inner
    }

    fn attribute_view(&self) -> &AstPlot {
        &self.inner
    }

    /// The number of axes of the current Frame, in which positions are given.
    fn current_naxes(&self) -> usize {
        AstFrame::naxes(&self.inner)
    }
}

#[wasm_bindgen]
impl Plot {
    /// A Plot of a copy of `frame`, a Frame, FrameSet or Plot, drawing in
    /// `graphbox`, `[x1, y1, x2, y2]` in graphics coordinates, onto which the
    /// box `basebox` of the base Frame maps; `options` are applied as `set`
    /// applies them.
    #[wasm_bindgen(constructor)]
    pub fn new(
        #[wasm_bindgen(unchecked_param_type = "FrameLike")] frame: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] graphbox: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] basebox: &[f64],
        options: Option<String>,
    ) -> Result<Plot, JsValue> {
        let frame = frame_arg(&frame, "frame")?;
        Ok(Plot {
            inner: crate::plot::new_plot(
                frame.as_ref(),
                graphbox,
                basebox,
                super::options(&options),
            )?,
        })
    }

    /// Draws a grid of coordinate lines, with tick marks, labels and a
    /// title, as the Plot's attributes say.
    pub fn grid(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf | SvgGrf")] grf: JsValue,
    ) -> Result<(), JsValue> {
        with_grf(&grf, |grf| self.inner.draw_grid(grf))
    }

    /// Draws the boundary of the region of valid coordinates; whether any of
    /// it lies inside the graphics box.
    pub fn border(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf | SvgGrf")] grf: JsValue,
    ) -> Result<bool, JsValue> {
        with_grf(&grf, |grf| self.inner.draw_border(grf))
    }

    /// Draws a line `length` long along axis `axis`, from 1, from `start`.
    #[wasm_bindgen(js_name = gridLine)]
    pub fn grid_line(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf | SvgGrf")] grf: JsValue,
        axis: f64,
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] start: &[f64],
        length: f64,
    ) -> Result<(), JsValue> {
        let naxes = self.current_naxes();
        let axis = frameset::axis(naxes, axis)?;
        points::check_point(start, naxes, "start")?;
        with_grf(&grf, |grf| {
            self.inner.draw_grid_line(grf, axis, start, length)
        })
    }

    /// Draws the geodesic curve from `start` to `finish`.
    pub fn curve(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf | SvgGrf")] grf: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] start: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] finish: &[f64],
    ) -> Result<(), JsValue> {
        let naxes = self.current_naxes();
        points::check_point(start, naxes, "start")?;
        points::check_point(finish, naxes, "finish")?;
        with_grf(&grf, |grf| self.inner.draw_curve(grf, start, finish))
    }

    /// Draws the curve a copy of `map` traces as its one input goes from 0
    /// to 1, its outputs positions in the current Frame.
    #[wasm_bindgen(js_name = genCurve)]
    pub fn gen_curve(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf | SvgGrf")] grf: JsValue,
        #[wasm_bindgen(unchecked_param_type = "MappingLike")] map: JsValue,
    ) -> Result<(), JsValue> {
        let map = mapping_arg(&map, "map")?;
        with_grf(&grf, |grf| self.inner.draw_gen_curve(grf, map.as_ref()))
    }

    /// Draws geodesic curves joining the positions in turn, one array per
    /// axis of the current Frame; NaN breaks the curve.
    #[wasm_bindgen(js_name = polyCurve)]
    pub fn poly_curve(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf | SvgGrf")] grf: JsValue,
        points: Vec<Float64Array>,
    ) -> Result<(), JsValue> {
        let positions = positions_arg(&points, self.current_naxes())?;
        with_grf(&grf, |grf| self.inner.draw_poly_curve(grf, &positions))
    }

    /// Draws a marker of the backend's type `type` at each position, one
    /// array per axis of the current Frame.
    pub fn mark(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf | SvgGrf")] grf: JsValue,
        points: Vec<Float64Array>,
        #[wasm_bindgen(js_name = "type")] marker: f64,
    ) -> Result<(), JsValue> {
        let positions = positions_arg(&points, self.current_naxes())?;
        let marker = whole::to_i32(marker, "type")?;
        with_grf(&grf, |grf| self.inner.draw_mark(grf, &positions, marker))
    }

    /// Draws `text` at `pos` in the current Frame, reading at right angles to
    /// the up vector `up` in graphics coordinates, justified by `just`.
    pub fn text(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf | SvgGrf")] grf: JsValue,
        text: &str,
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] pos: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] up: &[f64],
        #[wasm_bindgen(unchecked_param_type = "Justification")] just: &str,
    ) -> Result<(), JsValue> {
        points::check_point(pos, self.current_naxes(), "pos")?;
        let up = crate::plot::up_vector(up)?;
        let just = crate::plot::justification(just)?;
        with_grf(&grf, |grf| self.inner.draw_text(grf, text, pos, up, just))
    }

    /// Clips what is drawn from now on to the box from `lbnd` to `ubnd` in
    /// Frame `which`.
    pub fn clip(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "FrameRef")] which: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] lbnd: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] ubnd: &[f64],
    ) -> Result<(), JsValue> {
        let frameset = self.inner.frameset();
        let which = frame_ref_arg(frameset, &which, "which")?;
        let naxes = lib(frameset.frame(which))?.naxes();
        points::check_point(lbnd, naxes, "lbnd")?;
        points::check_point(ubnd, naxes, "ubnd")?;
        lib(self.inner.set_clip_region(which, lbnd, ubnd))
    }

    /// Removes the clipping `clip` set.
    #[wasm_bindgen(js_name = clearClip)]
    pub fn clear_clip(&mut self) -> Result<(), JsValue> {
        lib(self.inner.clear_clip_region())
    }

    /// The box enclosing what the last drawing method drew.
    #[wasm_bindgen(js_name = boundingBox, unchecked_return_type = "BoundingBox")]
    pub fn bounding_box(&self) -> Result<JsValue, JsValue> {
        let (lbnd, ubnd) = lib(self.inner.bounding_box())?;
        let pair = |v: [f32; 2]| numbers(&[f64::from(v[0]), f64::from(v[1])]);
        record(&[("lbnd", &pair(lbnd).into()), ("ubnd", &pair(ubnd).into())])
    }

    /// An attribute's value, as the text AST formats it. A default that
    /// depends on how the grid is drawn is worked out through `grf` when it
    /// is given, and through a silent logging backend when it is not.
    pub fn get(
        &mut self,
        name: &str,
        #[wasm_bindgen(unchecked_optional_param_type = "Grf | SvgGrf")] grf: JsValue,
    ) -> Result<String, JsValue> {
        if grf.is_undefined() {
            return lib(self.inner.get_attribute(name));
        }
        with_grf(&grf, |grf| self.inner.get_attribute_with_grf(name, grf))
    }
}

/// Positions given one `Float64Array` per axis of a current Frame of
/// `naxes` axes.
fn positions_arg(
    arrays: &[Float64Array],
    naxes: usize,
) -> Result<starlink_ast::coords::PointSet, JsValue> {
    float64_arrays(arrays, "points array")?;
    let columns: Vec<Vec<f64>> = arrays.iter().map(Float64Array::to_vec).collect();
    let columns: Vec<&[f64]> = columns.iter().map(Vec::as_slice).collect();
    Ok(crate::plot::positions(&columns, naxes, "points")?)
}

attribute_methods!(Plot, without get);
frame_methods!(Plot);
mapping_methods!(Plot);
frameset_methods!(Plot);

// ------------------------------------------------------------------------
// Plot3D
// ------------------------------------------------------------------------

/// Draw with `grf`, an object with the methods of the `Grf3D` interface,
/// called as a JavaScript backend; what it threw, or a `TypeError` for a
/// value it returned, is thrown in place of the library's error.
fn with_grf3d<T>(
    grf: &JsValue,
    draw: impl FnOnce(&mut dyn Grf3d) -> AstResult<T>,
) -> Result<T, JsValue> {
    let thrown = Rc::new(RefCell::new(None));
    let mut backend = JsGrf3d::new(grf, Rc::clone(&thrown))?;
    let result = draw(&mut backend);
    if let Some(value) = thrown.borrow_mut().take() {
        return Err(value);
    }
    lib(result)
}

/// A FrameSet that draws in three dimensions: the coordinate grid of a cube,
/// with tick marks and labels on its faces, through the 3-D backend each
/// drawing method is given. Its base Frame is the 3-D graphics coordinates.
#[wasm_bindgen]
pub struct Plot3D {
    pub(super) inner: AstPlot3D,
}

impl Plot3D {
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

    fn attribute_target(&mut self) -> &mut AstPlot3D {
        &mut self.inner
    }

    fn attribute_view(&self) -> &AstPlot3D {
        &self.inner
    }

    /// The number of axes of the current Frame, in which positions are given.
    fn current_naxes(&self) -> usize {
        AstFrame::naxes(&self.inner)
    }
}

#[wasm_bindgen]
impl Plot3D {
    /// A Plot3D of a copy of `frame`, a Frame, FrameSet, Plot or Plot3D,
    /// drawing in `graphbox`, `[x1, y1, z1, x2, y2, z2]` in graphics
    /// coordinates, onto which the box `basebox` of the base Frame maps;
    /// `options` are applied as `set` applies them.
    #[wasm_bindgen(constructor)]
    pub fn new(
        #[wasm_bindgen(unchecked_param_type = "FrameLike")] frame: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] graphbox: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] basebox: &[f64],
        options: Option<String>,
    ) -> Result<Plot3D, JsValue> {
        let frame = frame_arg(&frame, "frame")?;
        Ok(Plot3D {
            inner: crate::plot::new_plot3d(
                frame.as_ref(),
                graphbox,
                basebox,
                super::options(&options),
            )?,
        })
    }

    /// Draws a grid of coordinate lines on the faces of the cube, with tick
    /// marks, labels and a title, as the Plot3D's attributes say.
    pub fn grid(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf3D")] grf: JsValue,
    ) -> Result<(), JsValue> {
        with_grf3d(&grf, |grf| self.inner.draw_grid(grf))
    }

    /// Draws the boundary of the region of valid coordinates on the faces of
    /// the cube; whether any of it lies inside the graphics box.
    pub fn border(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf3D")] grf: JsValue,
    ) -> Result<bool, JsValue> {
        with_grf3d(&grf, |grf| self.inner.draw_border(grf))
    }

    /// Draws `text` at `pos` in the current Frame, in the plane normal to the
    /// Plot3D's `Norm` vector, reading at right angles to the up vector `up`
    /// in graphics coordinates, justified by `just`.
    pub fn text(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf3D")] grf: JsValue,
        text: &str,
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] pos: &[f64],
        #[wasm_bindgen(unchecked_param_type = "ArrayLike<number>")] up: &[f64],
        #[wasm_bindgen(unchecked_param_type = "Justification")] just: &str,
    ) -> Result<(), JsValue> {
        points::check_point(pos, self.current_naxes(), "pos")?;
        let up = crate::plot::up_vector(up)?;
        let just = crate::plot::justification(just)?;
        with_grf3d(&grf, |grf| self.inner.draw_text(grf, text, pos, up, just))
    }

    /// Draws a marker of the backend's type `type` at each position, one
    /// array per axis of the current Frame, in the plane normal to the
    /// Plot3D's `Norm` vector.
    pub fn mark(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Grf3D")] grf: JsValue,
        points: Vec<Float64Array>,
        #[wasm_bindgen(js_name = "type")] marker: f64,
    ) -> Result<(), JsValue> {
        let positions = positions_arg(&points, self.current_naxes())?;
        let marker = whole::to_i32(marker, "type")?;
        with_grf3d(&grf, |grf| self.inner.draw_mark(grf, &positions, marker))
    }
}

attribute_methods!(Plot3D);
frame_methods!(Plot3D);
mapping_methods!(Plot3D);
frameset_methods!(Plot3D);
