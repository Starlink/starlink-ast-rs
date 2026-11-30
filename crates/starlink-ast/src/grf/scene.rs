// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A 3-D backend that records what is drawn, as a scene.

use super::model3d::{Attr3d, DEFAULT_MM_PER_WORLD, char_height, text_extent};
use super::{Grf3d, GrfAttr, GrfCap, GrfPrimitive, Justification, TextBox3d, check_points3};
use crate::error::AstResult;

/// A polyline of a [`Scene`], with the line attributes in force when it was
/// drawn.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PolylineItem {
    x: Vec<f32>,
    y: Vec<f32>,
    z: Vec<f32>,
    colour: f64,
    width: f64,
    style: f64,
}

impl PolylineItem {
    /// The x coordinates of the points.
    pub fn x(&self) -> &[f32] {
        &self.x
    }

    /// The y coordinates of the points.
    pub fn y(&self) -> &[f32] {
        &self.y
    }

    /// The z coordinates of the points.
    pub fn z(&self) -> &[f32] {
        &self.z
    }

    /// The colour index.
    pub fn colour(&self) -> f64 {
        self.colour
    }

    /// The line width.
    pub fn width(&self) -> f64 {
        self.width
    }

    /// The line style.
    pub fn style(&self) -> f64 {
        self.style
    }
}

/// Markers of a [`Scene`], one at each point, with the marker attributes in
/// force when they were drawn.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct MarkersItem {
    x: Vec<f32>,
    y: Vec<f32>,
    z: Vec<f32>,
    marker: i32,
    norm: [f32; 3],
    colour: f64,
    size: f64,
}

impl MarkersItem {
    /// The x coordinates of the markers.
    pub fn x(&self) -> &[f32] {
        &self.x
    }

    /// The y coordinates of the markers.
    pub fn y(&self) -> &[f32] {
        &self.y
    }

    /// The z coordinates of the markers.
    pub fn z(&self) -> &[f32] {
        &self.z
    }

    /// The marker type.
    pub fn marker(&self) -> i32 {
        self.marker
    }

    /// The normal to the plane the markers are drawn in.
    pub fn norm(&self) -> [f32; 3] {
        self.norm
    }

    /// The colour index.
    pub fn colour(&self) -> f64 {
        self.colour
    }

    /// The marker size.
    pub fn size(&self) -> f64 {
        self.size
    }
}

/// A text of a [`Scene`], placed as [`Grf3d::text`] places it, with the text
/// attributes in force when it was drawn.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TextItem {
    text: String,
    reference: [f32; 3],
    just: Justification,
    up: [f32; 3],
    norm: [f32; 3],
    size: f64,
    colour: f64,
    font: f64,
    width: f64,
    style: f64,
}

impl TextItem {
    /// The text, never empty.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The reference point.
    pub fn reference(&self) -> [f32; 3] {
        self.reference
    }

    /// How the text is placed relative to its reference point.
    pub fn just(&self) -> Justification {
        self.just
    }

    /// The up vector of the text.
    pub fn up(&self) -> [f32; 3] {
        self.up
    }

    /// The normal to the text's plane, pointing to the side it is read from.
    pub fn norm(&self) -> [f32; 3] {
        self.norm
    }

    /// The text size.
    pub fn size(&self) -> f64 {
        self.size
    }

    /// The colour index.
    pub fn colour(&self) -> f64 {
        self.colour
    }

    /// The font.
    pub fn font(&self) -> f64 {
        self.font
    }

    /// The line width.
    pub fn width(&self) -> f64 {
        self.width
    }

    /// The line style.
    pub fn style(&self) -> f64 {
        self.style
    }
}

/// One drawing call recorded in a [`Scene`].
///
/// New kinds of item may be added, so a `match` on an item needs a
/// wildcard arm.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SceneItem {
    /// A polyline, from [`Grf3d::line`].
    Polyline(PolylineItem),
    /// Markers, from [`Grf3d::mark`].
    Markers(MarkersItem),
    /// A text, from [`Grf3d::text`].
    Text(TextItem),
}

/// What was drawn through a [`SceneGrf3d`]: its items in the order they were
/// drawn, and the scale its text was measured at.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Scene {
    items: Vec<SceneItem>,
    mm_per_world: f64,
}

impl Scene {
    /// The items, in the order they were drawn.
    pub fn items(&self) -> &[SceneItem] {
        &self.items
    }

    /// The scale text was measured at, in millimeters per world unit.
    pub fn mm_per_world(&self) -> f64 {
        self.mm_per_world
    }

    /// The number of items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether nothing was drawn.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// A [`Grf3d`] that draws nothing and records each polyline, set of markers
/// and text as an item of a [`Scene`], with the attributes of its primitive
/// in force at the time, so that a renderer can draw the scene afterwards.
///
/// It measures text as [`LogGrf3d`](super::LogGrf3d) does, in the text's own
/// plane at a scale in millimeters per world unit, 200 unless
/// [`set_scale`](SceneGrf3d::set_scale) says otherwise, so a scene is laid
/// out as the logging backend lays it out.
/// An empty text is not recorded.
///
/// # Examples
///
/// ```
/// use starlink_ast::grf::{Grf3d, SceneGrf3d, SceneItem};
///
/// let mut grf = SceneGrf3d::new();
/// grf.line(&[0.0, 1.0], &[0.0, 0.5], &[0.0, 0.25]).unwrap();
/// let scene = grf.finish();
/// match &scene.items()[0] {
///     SceneItem::Polyline(line) => assert_eq!(line.y(), &[0.0, 0.5]),
///     other => panic!("{other:?}"),
/// }
/// ```
// C: the drawing state of grf3d_log.c, recorded rather than drawn: what
// astG3DLine, astG3DMark and astG3DText (grf3d_log.c:732, 757, 786) and
// SvgText (grf3d_log.c:564) read from the attribute arrays, and the
// measurements of astG3DTxExt and astG3DQch.
#[derive(Debug, Clone)]
pub struct SceneGrf3d {
    scene: Scene,
    attrs: Attr3d,
}

impl Default for SceneGrf3d {
    fn default() -> Self {
        Self::new()
    }
}

impl SceneGrf3d {
    /// A recorder with an empty scene, every attribute of every primitive
    /// 1 and a scale of 200 mm per world unit.
    pub fn new() -> Self {
        Self {
            scene: Scene {
                items: Vec::new(),
                mm_per_world: DEFAULT_MM_PER_WORLD,
            },
            attrs: Attr3d::new(),
        }
    }

    /// Set the scale between world coordinates and physical size, in
    /// millimeters per world unit, by which text is measured.
    pub fn set_scale(&mut self, mm_per_world: f64) {
        self.scene.mm_per_world = mm_per_world;
    }

    /// The scene recorded so far.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// End recording and return the scene.
    pub fn finish(self) -> Scene {
        self.scene
    }

    fn get(&self, attr: GrfAttr, prim: GrfPrimitive) -> f64 {
        self.attrs.get(attr, prim)
    }
}

impl Grf3d for SceneGrf3d {
    // C: astG3DLine (grf3d_log.c:732) draws with the LINE width and colour.
    fn line(&mut self, x: &[f32], y: &[f32], z: &[f32]) -> AstResult<()> {
        check_points3("line", x, y, z)?;
        let item = PolylineItem {
            x: x.to_vec(),
            y: y.to_vec(),
            z: z.to_vec(),
            colour: self.get(GrfAttr::Colour, GrfPrimitive::Line),
            width: self.get(GrfAttr::Width, GrfPrimitive::Line),
            style: self.get(GrfAttr::Style, GrfPrimitive::Line),
        };
        self.scene.items.push(SceneItem::Polyline(item));
        Ok(())
    }

    // C: astG3DMark (grf3d_log.c:757) draws with the MARK colour.
    fn mark(
        &mut self,
        x: &[f32],
        y: &[f32],
        z: &[f32],
        marker: i32,
        norm: [f32; 3],
    ) -> AstResult<()> {
        check_points3("mark", x, y, z)?;
        let item = MarkersItem {
            x: x.to_vec(),
            y: y.to_vec(),
            z: z.to_vec(),
            marker,
            norm,
            colour: self.get(GrfAttr::Colour, GrfPrimitive::Mark),
            size: self.get(GrfAttr::Size, GrfPrimitive::Mark),
        };
        self.scene.items.push(SceneItem::Markers(item));
        Ok(())
    }

    // C: astG3DText (grf3d_log.c:786) skips SvgText for an empty text
    // (grf3d_log.c:795); SvgText draws with the TEXT size and colour.
    fn text(
        &mut self,
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> AstResult<()> {
        if text.is_empty() {
            return Ok(());
        }
        let item = TextItem {
            text: text.to_string(),
            reference,
            just,
            up,
            norm,
            size: self.get(GrfAttr::Size, GrfPrimitive::Text),
            colour: self.get(GrfAttr::Colour, GrfPrimitive::Text),
            font: self.get(GrfAttr::Font, GrfPrimitive::Text),
            width: self.get(GrfAttr::Width, GrfPrimitive::Text),
            style: self.get(GrfAttr::Style, GrfPrimitive::Text),
        };
        self.scene.items.push(SceneItem::Text(item));
        Ok(())
    }

    // C: astG3DTxExt (grf3d_log.c:905), as LogGrf3d measures it.
    fn text_extent(
        &mut self,
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> AstResult<TextBox3d> {
        text_extent(
            "astG3DTxExt",
            text,
            reference,
            just,
            up,
            norm,
            self.get(GrfAttr::Size, GrfPrimitive::Text),
            self.scene.mm_per_world,
        )
    }

    // C: astG3DQch (grf3d_log.c:780).
    fn char_height(&mut self) -> AstResult<f32> {
        Ok(char_height(
            self.get(GrfAttr::Size, GrfPrimitive::Text),
            self.scene.mm_per_world,
        ))
    }

    // C: astG3DAttr (grf3d_log.c:678).
    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        Ok(self.attrs.set(attr, value, prim).0)
    }

    // C: astG3DCap (grf3d_log.c:718) has no capabilities.
    fn cap(&mut self, _cap: GrfCap, _value: i32) -> bool {
        false
    }
}
