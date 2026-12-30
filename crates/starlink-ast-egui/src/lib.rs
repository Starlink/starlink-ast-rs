// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Draws the coordinate grids of [`starlink_ast`] with [`egui`].
//!
//! [`EguiGrf`] is a [`Grf`], the interface through which a
//! [`Plot`](starlink_ast::plot::Plot) draws.
//! It collects egui shapes, which the program then paints:
//!
//! ```no_run
//! use egui::{Rect, Ui};
//! use starlink_ast::error::AstResult;
//! use starlink_ast::frames::FrameSet;
//! use starlink_ast::plot::{Draw, Plot};
//! use starlink_ast_egui::EguiGrf;
//!
//! /// Draws the coordinate grid of an image of `nx` by `ny` pixels over `rect`.
//! fn paint_grid(ui: &Ui, rect: Rect, wcs: &FrameSet, nx: f64, ny: f64) -> AstResult<()> {
//!     // The labels go in a margin around the image.
//!     let (margin, w, h) = (60.0, rect.width(), rect.height());
//!     let graphics = [margin, margin, w - margin, h - margin];
//!     let mut plot = Plot::new(wcs, graphics, [0.5, 0.5, nx + 0.5, ny + 0.5])?;
//!
//!     let visuals = ui.visuals();
//!     let mut grf = EguiGrf::new(ui.ctx(), rect, visuals.text_color(), visuals.panel_fill);
//!     plot.draw_grid(&mut grf)?;
//!     ui.painter().extend(grf.into_shapes());
//!     Ok(())
//! }
//! ```
//!
//! Drawing a grid takes much longer than painting its shapes, so a program
//! that repaints often keeps the shapes and draws the grid again only when
//! the rectangle, the scale of the screen or the colors change.
//!
//! [`UnitGrf`] puts the unit square over an `EguiGrf`, which is what
//! [`project_scene`](starlink_ast::grf::project_scene) needs to draw a
//! [`Plot3D`](starlink_ast::plot3d::Plot3D).
//!
//! # Versions of egui
//!
//! egui's types are in this crate's interface, so a program must use the
//! same breaking release of egui as this crate does.
//! It is re-exported as [`egui`](mod@egui).
//!
//! # Coordinates and text
//!
//! Graphics coordinates are egui points, x to the right from the left edge
//! of the drawing rectangle and y upward from its bottom edge, so equal
//! distances on both axes are equal on the screen and
//! [`scales`](Grf::scales) is `[1, 1]`.
//! Text is laid out with egui's own fonts, so the boxes the Plot asks for
//! are the boxes egui draws the text in, and anything already drawn inside
//! a text's box is painted over with the background first.
//! The backend reports that it draws Unicode, so a Plot draws the minus
//! sign of a negative label as U+2212, which egui's default fonts hold.

use std::sync::Arc;

pub use egui;

use egui::{
    Color32, FontId, Galley, Pos2, Rect, Shape, Stroke, Vec2,
    epaint::{StrokeKind, TextShape},
};
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::grf::{Grf, GrfAttr, GrfCap, GrfPrimitive, HJust, Justification, TextBox, VJust};

/// The font size, in points, of text of size 1.
pub const BASE_FONT_SIZE: f32 = 12.0;
/// The width, in points, of lines of width 1.
pub const BASE_LINE_WIDTH: f32 = 1.0;
/// The size, in points, of markers of size 1.
pub const BASE_MARKER_SIZE: f32 = 6.0;
/// The smallest and largest font sizes, in points, that text is drawn at,
/// whatever its size; egui cannot lay out a glyph larger than its font
/// texture.
pub const FONT_SIZE_RANGE: (f32, f32) = (1.0, 200.0);

/// PGPLOT's colors 2 to 15.
const PGPLOT_COLOURS: [Color32; 14] = [
    Color32::from_rgb(0xFF, 0x00, 0x00),
    Color32::from_rgb(0x00, 0xFF, 0x00),
    Color32::from_rgb(0x00, 0x00, 0xFF),
    Color32::from_rgb(0x00, 0xFF, 0xFF),
    Color32::from_rgb(0xFF, 0x00, 0xFF),
    Color32::from_rgb(0xFF, 0xFF, 0x00),
    Color32::from_rgb(0xFF, 0x80, 0x00),
    Color32::from_rgb(0x80, 0xFF, 0x00),
    Color32::from_rgb(0x00, 0xFF, 0x80),
    Color32::from_rgb(0x00, 0x80, 0xFF),
    Color32::from_rgb(0x80, 0x00, 0xFF),
    Color32::from_rgb(0xFF, 0x00, 0x80),
    Color32::from_rgb(0x55, 0x55, 0x55),
    Color32::from_rgb(0xAA, 0xAA, 0xAA),
];

/// A [`Grf`] that collects egui shapes for a drawing rectangle.
///
/// It must be used inside an egui pass, such as the `ui` method of an eframe
/// app, where egui's fonts are ready.
///
/// Color index 0 is the background and 1 the foreground; 2 to 15 are
/// PGPLOT's colors, and any other index draws in the foreground color.
/// Text is always in egui's proportional font, whatever its font index.
pub struct EguiGrf {
    ctx: egui::Context,
    /// Whether text first paints the background over its box.
    erase_under_text: bool,
    /// The screen position of graphics coordinates (0, 0).
    origin: Pos2,
    foreground: Color32,
    background: Color32,
    shapes: Vec<Shape>,
    /// Style, width, size, font and color, for text, lines and markers.
    attrs: [[f64; 5]; 3],
}

fn attr_index(attr: GrfAttr) -> usize {
    match attr {
        GrfAttr::Style => 0,
        GrfAttr::Width => 1,
        GrfAttr::Size => 2,
        GrfAttr::Font => 3,
        GrfAttr::Colour => 4,
    }
}

fn prim_index(prim: GrfPrimitive) -> usize {
    match prim {
        GrfPrimitive::Text => 0,
        GrfPrimitive::Line => 1,
        GrfPrimitive::Mark => 2,
    }
}

fn grf_error(message: String) -> AstError {
    AstError::new(ErrorCode::Grfer, message)
}

fn check_lengths(x: &[f32], y: &[f32]) -> AstResult<()> {
    if x.len() == y.len() {
        Ok(())
    } else {
        Err(grf_error(format!(
            "EguiGrf: {} x coordinates were given with {} y coordinates.",
            x.len(),
            y.len()
        )))
    }
}

/// A multiple at or below zero counts as 1.
fn positive(v: f64) -> f32 {
    if v > 0.0 { v as f32 } else { 1.0 }
}

impl EguiGrf {
    /// A backend drawing in `rect`, with color index 1 `foreground` and color index 0
    /// `background`.
    pub fn new(ctx: &egui::Context, rect: Rect, foreground: Color32, background: Color32) -> Self {
        Self {
            ctx: ctx.clone(),
            erase_under_text: true,
            origin: rect.left_bottom(),
            foreground,
            background,
            shapes: Vec::new(),
            attrs: [[1.0; 5]; 3],
        }
    }

    /// Whether text paints the background over its box before the text.
    /// On by default; switch it off when the caller blanks under text itself.
    pub fn set_erase_under_text(&mut self, on: bool) {
        self.erase_under_text = on;
    }

    /// The shapes drawn so far, in screen coordinates.
    pub fn into_shapes(self) -> Vec<Shape> {
        self.shapes
    }

    /// The screen position of graphics coordinates `(x, y)`: the origin is
    /// the drawing rectangle's bottom-left corner and `y` increases upward.
    pub fn to_screen(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(self.origin.x + x, self.origin.y - y)
    }

    fn get(&self, attr: GrfAttr, prim: GrfPrimitive) -> f64 {
        self.attrs[prim_index(prim)][attr_index(attr)]
    }

    fn colour(&self, prim: GrfPrimitive) -> Color32 {
        match self.get(GrfAttr::Colour, prim).round() {
            0.0 => self.background,
            c if (2.0..=15.0).contains(&c) => PGPLOT_COLOURS[c as usize - 2],
            _ => self.foreground,
        }
    }

    fn stroke(&self, prim: GrfPrimitive) -> Stroke {
        let width = BASE_LINE_WIDTH * positive(self.get(GrfAttr::Width, prim));
        Stroke::new(width, self.colour(prim))
    }

    fn font(&self) -> FontId {
        let multiple = self.get(GrfAttr::Size, GrfPrimitive::Text);
        let size = if multiple.is_finite() && multiple > 0.0 {
            (BASE_FONT_SIZE * multiple as f32).clamp(FONT_SIZE_RANGE.0, FONT_SIZE_RANGE.1)
        } else {
            BASE_FONT_SIZE
        };
        FontId::proportional(size)
    }

    /// The text's galley, its box, and the direction it reads, in graphics
    /// coordinates; `None` for empty text.
    fn layout(
        &self,
        text: &str,
        x: f32,
        y: f32,
        just: Justification,
        up: [f32; 2],
    ) -> AstResult<Option<(Arc<Galley>, TextBox, Vec2)>> {
        let len = up[0].hypot(up[1]);
        if len == 0.0 {
            return Err(grf_error(
                "EguiGrf: the up vector of text has zero length.".to_owned(),
            ));
        }
        if text.is_empty() {
            return Ok(None);
        }
        let galley = self
            .ctx
            .fonts_mut(|f| f.layout_no_wrap(text.to_owned(), self.font(), Color32::PLACEHOLDER));
        let (w, h) = (galley.size().x, galley.size().y);
        // The baseline's distance below the top of the text.
        let ascent = galley
            .rows
            .first()
            .and_then(|r| r.row.glyphs.first().map(|g| r.pos.y + g.pos.y))
            .unwrap_or(h);
        let n = Vec2::new(up[0] / len, up[1] / len);
        let d = Vec2::new(n.y, -n.x);
        let top = match just.vertical {
            VJust::Top => 0.0,
            VJust::Centre => 0.5 * h,
            VJust::Baseline => ascent,
            VJust::Bottom => h,
        };
        let left = match just.horizontal {
            HJust::Left => 0.0,
            HJust::Centre => 0.5 * w,
            HJust::Right => w,
        };
        let c0 = Vec2::new(x, y) - left * d + (top - h) * n;
        let c1 = c0 + w * d;
        let c2 = c1 + h * n;
        let c3 = c0 + h * n;
        let tb = TextBox {
            x: [c0.x, c1.x, c2.x, c3.x],
            y: [c0.y, c1.y, c2.y, c3.y],
        };
        Ok(Some((galley, tb, d)))
    }

    fn mark_at(&mut self, c: Pos2, marker: i32) {
        let stroke = self.stroke(GrfPrimitive::Mark);
        let colour = self.colour(GrfPrimitive::Mark);
        let s = BASE_MARKER_SIZE * positive(self.get(GrfAttr::Size, GrfPrimitive::Mark));
        let r = 0.5 * s;
        let arm = |angle: f32| {
            let v = r * Vec2::angled(angle);
            Shape::line_segment([c - v, c + v], stroke)
        };
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6};
        match marker {
            1 => self
                .shapes
                .push(Shape::circle_filled(c, stroke.width.max(1.0), colour)),
            2 => self.shapes.extend([arm(0.0), arm(FRAC_PI_2)]),
            3 => self
                .shapes
                .extend([arm(FRAC_PI_2), arm(FRAC_PI_6), arm(-FRAC_PI_6)]),
            5 => self.shapes.extend([arm(FRAC_PI_4), arm(-FRAC_PI_4)]),
            6 => self.shapes.push(Shape::rect_stroke(
                Rect::from_center_size(c, Vec2::splat(s)),
                0.0,
                stroke,
                StrokeKind::Middle,
            )),
            _ => self.shapes.push(Shape::circle_stroke(c, r, stroke)),
        }
    }
}

impl Grf for EguiGrf {
    fn line(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        check_lengths(x, y)?;
        if x.len() < 2 {
            return Ok(());
        }
        let points: Vec<Pos2> = x
            .iter()
            .zip(y)
            .map(|(&x, &y)| self.to_screen(x, y))
            .collect();
        let stroke = self.stroke(GrfPrimitive::Line);
        let w = stroke.width;
        match self.get(GrfAttr::Style, GrfPrimitive::Line).round() {
            2.0 | 3.0 | 5.0 => {
                self.shapes
                    .extend(Shape::dashed_line(&points, stroke, 6.0 * w, 4.0 * w))
            }
            4.0 => self
                .shapes
                .extend(Shape::dashed_line(&points, stroke, w, 3.0 * w)),
            _ => self.shapes.push(Shape::line(points, stroke)),
        }
        Ok(())
    }

    fn mark(&mut self, x: &[f32], y: &[f32], marker: i32) -> AstResult<()> {
        check_lengths(x, y)?;
        for (&x, &y) in x.iter().zip(y) {
            let c = self.to_screen(x, y);
            self.mark_at(c, marker);
        }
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
        if let Some((galley, tb, d)) = self.layout(text, x, y, just, up)? {
            // Erase what is under the text's box first, as the C library's
            // PGPLOT and PLplot backends do, so that grid lines stop short
            // of the labels drawn across them.
            if self.erase_under_text {
                let corners = (0..4).map(|i| self.to_screen(tb.x[i], tb.y[i])).collect();
                self.shapes.push(Shape::convex_polygon(
                    corners,
                    self.background,
                    Stroke::NONE,
                ));
            }
            let pos = self.to_screen(tb.x[3], tb.y[3]);
            // egui turns text clockwise on a screen whose y runs down.
            let angle = (-d.y).atan2(d.x);
            let colour = self.colour(GrfPrimitive::Text);
            self.shapes
                .push(TextShape::new(pos, galley, colour).with_angle(angle).into());
        }
        Ok(())
    }

    fn fill_polygon(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        check_lengths(x, y)?;
        let points = x
            .iter()
            .zip(y)
            .map(|(&x, &y)| self.to_screen(x, y))
            .collect();
        self.shapes
            .push(Shape::convex_polygon(points, self.background, Stroke::NONE));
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
        Ok(self.layout(text, x, y, just, up)?.map_or(
            TextBox {
                x: [0.0; 4],
                y: [0.0; 4],
            },
            |(_, tb, _)| tb,
        ))
    }

    fn char_height(&mut self) -> AstResult<[f32; 2]> {
        let font = self.font();
        let r = self.ctx.fonts_mut(|f| f.row_height(&font));
        Ok([r, r])
    }

    fn scales(&mut self) -> AstResult<[f32; 2]> {
        Ok([1.0, 1.0])
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        let slot = &mut self.attrs[prim_index(prim)][attr_index(attr)];
        let old = *slot;
        if let Some(v) = value {
            *slot = v;
        }
        Ok(old)
    }

    fn cap(&mut self, cap: GrfCap, _value: i32) -> bool {
        // egui lays out and draws any Unicode text with its own fonts.
        matches!(cap, GrfCap::Scales | GrfCap::Unicode)
    }
}

/// A [`Grf`] over an [`EguiGrf`] that takes graphics coordinates in the unit
/// square and scales them to the backend's `width` by `height` points.
///
/// The text up vector is passed through unchanged: it is a direction in
/// page pixels whose angle the backend reads on the page, so scaling it
/// would turn text wrongly in a rectangle that is not square.
pub struct UnitGrf<'a> {
    inner: &'a mut EguiGrf,
    width: f32,
    height: f32,
}

impl<'a> UnitGrf<'a> {
    /// An adapter over `inner` mapping the unit square to `width` by `height` points.
    pub fn new(inner: &'a mut EguiGrf, width: f32, height: f32) -> Self {
        Self {
            inner,
            width,
            height,
        }
    }

    fn scale(&self, v: &[f32], by: f32) -> Vec<f32> {
        v.iter().map(|&v| v * by).collect()
    }

    fn unscale_box(&self, tb: TextBox) -> TextBox {
        TextBox {
            x: tb.x.map(|v| v / self.width),
            y: tb.y.map(|v| v / self.height),
        }
    }
}

impl Grf for UnitGrf<'_> {
    fn line(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        let (x, y) = (self.scale(x, self.width), self.scale(y, self.height));
        self.inner.line(&x, &y)
    }

    fn mark(&mut self, x: &[f32], y: &[f32], marker: i32) -> AstResult<()> {
        let (x, y) = (self.scale(x, self.width), self.scale(y, self.height));
        self.inner.mark(&x, &y, marker)
    }

    fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        just: Justification,
        up: [f32; 2],
    ) -> AstResult<()> {
        self.inner
            .text(text, x * self.width, y * self.height, just, up)
    }

    fn text_extent(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        just: Justification,
        up: [f32; 2],
    ) -> AstResult<TextBox> {
        let tb = self
            .inner
            .text_extent(text, x * self.width, y * self.height, just, up)?;
        Ok(self.unscale_box(tb))
    }

    fn fill_polygon(&mut self, x: &[f32], y: &[f32]) -> AstResult<()> {
        let (x, y) = (self.scale(x, self.width), self.scale(y, self.height));
        self.inner.fill_polygon(&x, &y)
    }

    fn char_height(&mut self) -> AstResult<[f32; 2]> {
        let [w, h] = self.inner.char_height()?;
        Ok([w / self.width, h / self.height])
    }

    fn scales(&mut self) -> AstResult<[f32; 2]> {
        self.inner.scales()
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        self.inner.attr(attr, value, prim)
    }

    fn cap(&mut self, cap: GrfCap, value: i32) -> bool {
        self.inner.cap(cap, value)
    }

    fn flush(&mut self) -> AstResult<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{self, Color32, Pos2, RawInput, Rect, Shape, epaint::ColorMode};
    use starlink_ast::error::ErrorCode;
    use starlink_ast::grf::{Grf, GrfAttr, GrfPrimitive, HJust, Justification, VJust};
    use starlink_ast::plot::{Draw, Plot};
    use starlink_ast::{AnyObject, Channel, FitsChan};

    const SCREEN: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0));

    /// Run `f` inside an egui pass on an 800 by 600 screen, with
    /// `ppp` physical pixels per point, on a backend over the whole screen
    /// with a white foreground and a black background.
    fn with_grf<R>(ppp: f32, f: impl FnOnce(EguiGrf) -> R) -> R {
        let ctx = egui::Context::default();
        let mut input = RawInput {
            screen_rect: Some(SCREEN),
            ..Default::default()
        };
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(ppp);
        let mut f = Some(f);
        let mut result = None;
        let output = ctx.run_ui(input, |ui| {
            let grf = EguiGrf::new(ui.ctx(), SCREEN, Color32::WHITE, Color32::BLACK);
            result = Some((f.take().unwrap())(grf));
        });
        output.drop_without_applying_deltas();
        result.unwrap()
    }

    #[test]
    fn to_screen_maps_the_origin_to_the_rects_bottom_left() {
        let rect = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(110.0, 220.0));
        let grf = EguiGrf::new(
            &egui::Context::default(),
            rect,
            Color32::WHITE,
            Color32::BLACK,
        );
        assert_eq!(grf.to_screen(0.0, 0.0), Pos2::new(10.0, 220.0));
        assert_eq!(grf.to_screen(100.0, 200.0), Pos2::new(110.0, 20.0));
    }

    fn just(v: VJust, h: HJust) -> Justification {
        Justification::new(v, h)
    }

    fn mean(b: &starlink_ast::grf::TextBox) -> (f32, f32) {
        (b.x.iter().sum::<f32>() / 4.0, b.y.iter().sum::<f32>() / 4.0)
    }

    fn side(b: &starlink_ast::grf::TextBox, i: usize, j: usize) -> f32 {
        (b.x[j] - b.x[i]).hypot(b.y[j] - b.y[i])
    }

    /// The backend tells a Plot it draws Unicode, and egui's default fonts
    /// hold the characters a Plot's labels use beyond ASCII: the minus sign
    /// it draws for a negative label, and the micro sign, Ångström and
    /// degree sign of units and titles.
    #[test]
    fn draws_unicode_with_the_glyphs_labels_use() {
        with_grf(1.0, |mut g| {
            assert!(g.cap(GrfCap::Unicode, 0));
            let font = g.font();
            for c in ["\u{2212}", "µ", "Å", "°"] {
                assert!(
                    g.ctx.fonts_mut(|f| f.has_glyphs(&font, c)),
                    "no glyph for {c}"
                );
            }
            // A character the default fonts lack, so the check can fail.
            assert!(!g.ctx.fonts_mut(|f| f.has_glyphs(&font, "漢")));
        });
    }

    #[test]
    fn attr_returns_the_previous_value() {
        with_grf(1.0, |mut g| {
            let line = GrfPrimitive::Line;
            assert_eq!(g.attr(GrfAttr::Colour, Some(3.0), line).unwrap(), 1.0);
            assert_eq!(g.attr(GrfAttr::Colour, None, line).unwrap(), 3.0);
            assert_eq!(
                g.attr(GrfAttr::Colour, None, GrfPrimitive::Text).unwrap(),
                1.0
            );
        });
    }

    #[test]
    fn color_one_is_the_foreground() {
        let shapes = with_grf(1.0, |mut g| {
            g.line(&[10.0, 20.0], &[10.0, 20.0]).unwrap();
            g.into_shapes()
        });
        let [Shape::Path(path)] = shapes.as_slice() else {
            panic!("expected one path, got {shapes:?}");
        };
        assert_eq!(path.stroke.color, ColorMode::Solid(Color32::WHITE));
    }

    #[test]
    fn empty_text_has_a_zero_box() {
        let b = with_grf(1.0, |mut g| {
            let j = just(VJust::Centre, HJust::Centre);
            g.text_extent("", 100.0, 200.0, j, [0.0, 1.0]).unwrap()
        });
        assert_eq!(b.x, [0.0; 4]);
        assert_eq!(b.y, [0.0; 4]);
    }

    #[test]
    fn zero_up_vector_is_an_error() {
        let err = with_grf(1.0, |mut g| {
            let j = just(VJust::Centre, HJust::Centre);
            g.text_extent("a", 100.0, 200.0, j, [0.0, 0.0]).unwrap_err()
        });
        assert_eq!(err.code(), ErrorCode::Grfer);
    }

    #[test]
    fn mismatched_coordinates_are_an_error() {
        with_grf(1.0, |mut g| {
            assert_eq!(
                g.line(&[0.0, 1.0], &[0.0]).unwrap_err().code(),
                ErrorCode::Grfer
            );
            assert_eq!(
                g.mark(&[0.0, 1.0], &[0.0], 1).unwrap_err().code(),
                ErrorCode::Grfer
            );
        });
    }

    #[test]
    fn centered_text_is_centered_at_any_angle() {
        with_grf(1.0, |mut g| {
            let j = just(VJust::Centre, HJust::Centre);
            let flat = g.text_extent("Label", 100.0, 200.0, j, [0.0, 1.0]).unwrap();
            let (w, h) = (side(&flat, 0, 1), side(&flat, 0, 3));
            assert!(w > h && h > 0.0);
            for up in [[0.0, 1.0], [-1.0, 0.0], [1.0, 1.0], [0.0, -1.0]] {
                let b = g.text_extent("Label", 100.0, 200.0, j, up).unwrap();
                let (mx, my) = mean(&b);
                assert!(
                    (mx - 100.0).abs() < 1e-3 && (my - 200.0).abs() < 1e-3,
                    "{up:?}"
                );
                assert!((side(&b, 0, 1) - w).abs() < 1e-3, "{up:?}");
                assert!((side(&b, 0, 3) - h).abs() < 1e-3, "{up:?}");
            }
        });
    }

    #[test]
    fn justification_places_the_box() {
        with_grf(1.0, |mut g| {
            let up = [0.0, 1.0];
            let b = g
                .text_extent(
                    "Label",
                    100.0,
                    200.0,
                    just(VJust::Baseline, HJust::Left),
                    up,
                )
                .unwrap();
            assert_eq!(b.x[0], 100.0);
            assert!(b.y[0] < 200.0 && b.y[3] > 200.0);
            let b = g
                .text_extent("Label", 100.0, 200.0, just(VJust::Top, HJust::Right), up)
                .unwrap();
            assert_eq!((b.x[2], b.y[2]), (100.0, 200.0));
        });
    }

    #[test]
    fn drawn_text_starts_at_its_box() {
        let (b, shapes) = with_grf(1.0, |mut g| {
            let (j, up) = (just(VJust::Baseline, HJust::Left), [-1.0, 0.0]);
            let b = g.text_extent("Label", 100.0, 200.0, j, up).unwrap();
            g.text("Label", 100.0, 200.0, j, up).unwrap();
            (b, g.into_shapes())
        });
        let [_, Shape::Text(t)] = shapes.as_slice() else {
            panic!("expected an erased box then text, got {shapes:?}");
        };
        // Graphics y runs up from the bottom of the screen.
        let corner = Pos2::new(b.x[3], SCREEN.bottom() - b.y[3]);
        assert!((t.pos - corner).length() < 1e-3, "{:?} {corner:?}", t.pos);
        assert!((t.angle + std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn text_erases_what_is_under_its_box() {
        let (b, shapes) = with_grf(1.0, |mut g| {
            let (j, up) = (just(VJust::Centre, HJust::Centre), [1.0, 1.0]);
            let b = g.text_extent("Label", 100.0, 200.0, j, up).unwrap();
            g.text("Label", 100.0, 200.0, j, up).unwrap();
            (b, g.into_shapes())
        });
        let [Shape::Path(erase), Shape::Text(_)] = shapes.as_slice() else {
            panic!("expected an erased box then text, got {shapes:?}");
        };
        assert!(erase.closed);
        assert_eq!(erase.fill, Color32::BLACK);
        let corners: Vec<Pos2> = (0..4)
            .map(|i| Pos2::new(b.x[i], SCREEN.bottom() - b.y[i]))
            .collect();
        assert_eq!(erase.points, corners);
    }

    #[test]
    fn char_height_is_in_points_at_any_scale() {
        let one = with_grf(1.0, |mut g| g.char_height().unwrap());
        let two = with_grf(2.0, |mut g| g.char_height().unwrap());
        assert!((one[0] - two[0]).abs() <= 1.0, "{one:?} {two:?}");
        let big = with_grf(1.0, |mut g| {
            g.attr(GrfAttr::Size, Some(2.0), GrfPrimitive::Text)
                .unwrap();
            g.char_height().unwrap()
        });
        let ratio = big[1] / one[1];
        assert!((1.8..=2.2).contains(&ratio), "{ratio}");
    }

    #[test]
    fn a_plot_draws_its_grid_in_the_rect() {
        let header = "CTYPE1  = 'RA---TAN'\n\
                      CTYPE2  = 'DEC--TAN'\n\
                      CRPIX1  = 50.5\n\
                      CRPIX2  = 50.5\n\
                      CRVAL1  = 150.1\n\
                      CRVAL2  = 2.2\n\
                      CDELT1  = -0.01\n\
                      CDELT2  = 0.01\n\
                      END";
        let wcs = match FitsChan::from_header(header).unwrap().read().unwrap() {
            Some(AnyObject::FrameSet(wcs)) => wcs,
            other => panic!("not a FrameSet: {other:?}"),
        };
        let shapes = with_grf(1.0, |mut g| {
            let graphics = [100.0, 100.0, 700.0, 500.0];
            let mut plot = Plot::new(&wcs, graphics, [0.5, 0.5, 100.5, 100.5]).unwrap();
            plot.draw_grid(&mut g).unwrap();
            g.into_shapes()
        });
        let labels: Vec<&str> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"Right ascension"), "{labels:?}");
        assert!(labels.contains(&"Declination"), "{labels:?}");
        for s in &shapes {
            assert!(SCREEN.contains_rect(s.visual_bounding_rect()), "{s:?}");
        }
    }

    fn convex_points(s: &Shape) -> Option<(Vec<Pos2>, Color32)> {
        match s {
            Shape::Path(p) => match p.fill {
                c if c != Color32::TRANSPARENT => Some((p.points.clone(), c)),
                _ => None,
            },
            _ => None,
        }
    }

    #[test]
    fn fill_polygon_paints_a_background_polygon() {
        let shapes = with_grf(1.0, |mut g| {
            g.fill_polygon(&[10.0, 50.0, 50.0], &[20.0, 20.0, 60.0])
                .unwrap();
            g.into_shapes()
        });
        assert_eq!(shapes.len(), 1);
        let (points, colour) = convex_points(&shapes[0]).expect("a filled path");
        assert_eq!(colour, Color32::BLACK);
        assert_eq!(
            points,
            vec![
                Pos2::new(10.0, 580.0),
                Pos2::new(50.0, 580.0),
                Pos2::new(50.0, 540.0)
            ]
        );
    }

    #[test]
    fn blanking_can_be_switched_off() {
        let count = |erase: bool| {
            with_grf(1.0, |mut g| {
                g.set_erase_under_text(erase);
                g.text(
                    "abc",
                    100.0,
                    100.0,
                    just(VJust::Bottom, HJust::Left),
                    [0.0, 1.0],
                )
                .unwrap();
                g.into_shapes()
            })
        };
        let on = count(true);
        assert_eq!(on.len(), 2);
        assert!(convex_points(&on[0]).is_some());
        let off = count(false);
        assert_eq!(off.len(), 1);
        assert!(matches!(off[0], Shape::Text(_)));
    }

    #[test]
    fn unit_grf_scales_to_the_rect() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::new(10.0, 20.0), egui::Vec2::new(200.0, 100.0));
        let mut input = RawInput {
            screen_rect: Some(SCREEN),
            ..Default::default()
        };
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(1.0);
        let output = ctx.run_ui(input, |ui| {
            let mut inner = EguiGrf::new(ui.ctx(), rect, Color32::WHITE, Color32::BLACK);
            let (tb, tb_inner, ch);
            {
                let mut u = UnitGrf::new(&mut inner, 200.0, 100.0);
                u.mark(&[0.5], &[0.5], 1).unwrap();
                let j = just(VJust::Centre, HJust::Centre);
                tb = u.text_extent("abc", 0.5, 0.5, j, [0.0, 1.0]).unwrap();
                ch = u.char_height().unwrap();
            }
            tb_inner = inner
                .text_extent(
                    "abc",
                    100.0,
                    50.0,
                    just(VJust::Centre, HJust::Centre),
                    [0.0, 1.0],
                )
                .unwrap();
            for i in 0..4 {
                assert!((tb.x[i] * 200.0 - tb_inner.x[i]).abs() < 1e-3);
                assert!((tb.y[i] * 100.0 - tb_inner.y[i]).abs() < 1e-3);
            }
            let h = inner.char_height().unwrap();
            assert!((ch[0] * 200.0 - h[0]).abs() < 1e-3);
            assert!((ch[1] * 100.0 - h[1]).abs() < 1e-3);
            // The text box is centered on the unit square's center.
            let (mx, my) = mean(&tb);
            assert!((mx - 0.5).abs() < 1e-4 && (my - 0.5).abs() < 1e-4);
            let shapes = inner.into_shapes();
            match &shapes[0] {
                Shape::Circle(c) => assert_eq!(c.center, Pos2::new(110.0, 70.0)),
                other => panic!("{other:?}"),
            }
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn unit_grf_passes_the_up_vector_unscaled() {
        let angle = |shapes: Vec<Shape>| match shapes.last() {
            Some(Shape::Text(t)) => t.angle,
            other => panic!("{other:?}"),
        };
        let j = just(VJust::Bottom, HJust::Left);
        let direct = with_grf(1.0, |mut g| {
            g.text("abc", 100.0, 50.0, j, [-3.0, 4.0]).unwrap();
            angle(g.into_shapes())
        });
        let unit = with_grf(1.0, |mut g| {
            UnitGrf::new(&mut g, 200.0, 100.0)
                .text("abc", 0.5, 0.5, j, [-3.0, 4.0])
                .unwrap();
            angle(g.into_shapes())
        });
        assert!((direct - unit).abs() < 1e-6, "{direct} {unit}");
    }
}
