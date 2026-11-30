// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Drawing a recorded 3-D [`Scene`] through a [`Camera`] onto a 2-D
//! backend.
//!
//! Each point is projected by the camera onto its screen, and the screen
//! [`Window`] is mapped onto the backend's graphics coordinates 0 to 1 on
//! each axis, so the window fills the page.
//! A point the camera cannot project is dropped from its polyline, and a
//! marker there is not drawn.
//! Text is drawn at its projected reference point, turned to its projected
//! baseline and as high as its projected character height, with its
//! justification adjusted so that text seen from behind or upside down reads
//! normally from the camera while keeping its place on the screen.
//! For a view a user turns, text can instead be drawn screen-aligned, at the
//! size it would have facing the camera at its depth, so that it stays
//! readable when its face is seen edge on.
// C: the SVG halves of astG3DLine, astG3DMark and astG3DText in
// grf3d_log.c (astG3DLine 738-752, astG3DMark 765-774, SvgText 564-655 and
// FlipTextAxes 505-561), drawn through a Grf rather than written as SVG.
// Every local C declares `float` is `f32` here and every `double` an `f64`,
// in C's order of operations. The page mapping SvgX/SvgY (465-472) is split
// between the projector, which forms the quotient `(h - x1) / (x2 - x1)`,
// and the backend, which scales it by the page size and rounds, so that an
// `SvgGrf` writes the pixels C writes.

use super::camera::{Camera, Window};
use super::model3d::{DEFAULT_CHR_HT, chr_ht_mm, dot_product, text_axes, text_box, vector_sub};
use super::scene::{MarkersItem, PolylineItem, Scene, SceneItem, TextItem};
use super::{Grf, GrfAttr, GrfPrimitive, HJust, Justification, VJust};
use crate::error::AstResult;

/// The page height in mm for which a text of size 1 is drawn at the
/// backend's default size.
// C: PAGE_HEIGHT_MM (grf3d_log.c:75).
const PAGE_HEIGHT_MM: f64 = 200.0;

/// The pixel height of a text of size 1 on an [`SvgGrf`](super::SvgGrf)
/// page, below which a text's size is not taken.
// C: SVG_FONT_PX (grf3d_log.c:76).
const SVG_FONT_PX: f64 = 14.0;

/// How [`project_scene`] draws.
///
/// More options may be added, so start from the default and change the
/// fields wanted:
///
/// ```
/// use starlink_ast::grf::ProjectOptions;
///
/// let mut options = ProjectOptions::default();
/// options.erase = false;
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ProjectOptions {
    /// The width in pixels of the page the backend draws graphics
    /// coordinates 0 to 1 across, by which the angle of text is found. The
    /// default is 720, an [`SvgGrf`](super::SvgGrf)'s default width.
    pub page_width: u32,
    /// The height in pixels of the page the backend draws graphics
    /// coordinates 0 to 1 up, by which the angle and size of text are found.
    /// The default is 540, an [`SvgGrf`](super::SvgGrf)'s default height.
    pub page_height: u32,
    /// Fill each text's box, as the camera sees it, with the background
    /// through [`Grf::fill_polygon`] before drawing the text, so lines drawn
    /// earlier stop short of labels. A text whose box the camera cannot
    /// project in full is then not drawn at all. The default is `true`.
    /// Ignored when `screen_aligned_text` is set.
    pub erase: bool,
    /// Draw each text at the size it would have facing the camera at its
    /// depth, rather than at its projected character height, for views a
    /// user turns, in which a text whose face is seen edge on would otherwise
    /// shrink to a pixel.
    /// The character height is measured along the camera's up direction
    /// from the text's reference point, so the text keeps the size the plot
    /// laid it out at when seen face on, and scales with the graphics as the
    /// camera moves closer or further away.
    /// The text is still turned to its projected baseline, flipped and
    /// justified to read normally from the camera, and not drawn when the
    /// camera cannot project its reference point, one character height up it
    /// or along the camera's up direction, or one world unit along its
    /// baseline; no box is projected, so a box corner the camera cannot
    /// project does not stop it being drawn.
    /// The projector then draws no box under the text, whatever `erase`
    /// says, so blanking is left to the backend's own: an
    /// [`SvgGrf`](super::SvgGrf) is built with
    /// [`SvgOptions::erase_under_text`](super::SvgOptions::erase_under_text)
    /// `true` in this mode.
    /// The default is `false`, drawing text in its own plane as seen by the
    /// camera.
    pub screen_aligned_text: bool,
}

impl Default for ProjectOptions {
    // C: svg_w, svg_h and svg_erase (grf3d_log.c:110-112).
    fn default() -> Self {
        Self {
            page_width: 720,
            page_height: 540,
            erase: true,
            screen_aligned_text: false,
        }
    }
}

/// Draw `scene` onto `grf` as `camera` sees it, with `window` of its screen
/// filling the backend's graphics coordinates 0 to 1 on each axis.
///
/// The items are drawn in the order they were recorded, each with the
/// colour, and for a polyline the width, recorded with it; every attribute
/// set on `grf` is restored afterwards.
///
/// A polyline is drawn through the points the camera can project, and a
/// marker at each such point.
/// A text is drawn at its projected reference point, with an up vector
/// along the projected baseline turned a quarter turn anticlockwise on a page
/// of `options.page_width` by `options.page_height` pixels, and a text size
/// of its projected character height relative to the height of a character
/// of size 1 on a 200 mm page that high; a size giving less than one pixel at
/// 14 pixels per unit, as for text seen edge on, is raised to that.
/// Text seen from behind is mirrored so that it reads left to right, and
/// text seen upside down is turned half a turn, each with its justification
/// changed to keep its place on the screen.
/// A text the camera cannot project at its reference point, one character
/// height up it or one world unit along its baseline is not drawn, nor, with
/// `options.screen_aligned_text`, one character height along the camera's up
/// direction from it.
///
/// The up vector handed to [`Grf::text`] is in page pixels, a direction
/// whose angle the backend reads on the page; a backend or adapter must pass
/// it through unscaled.
///
/// With `options.screen_aligned_text` the character height is taken along
/// the camera's up direction instead, the size the text would have facing
/// the camera at its depth, and no box is filled under it, the rest as
/// above.
///
/// The font-size clamp and the pixel offsets assume the backend's page is
/// `options.page_width` by `options.page_height` pixels, with no equal-aspect
/// (square) mapping such as [`SvgGrf`](super::SvgGrf)'s.
///
/// With `options.erase` the box under each text is filled first through
/// [`Grf::fill_polygon`]; a backend that blanks under text itself must have
/// that turned off, since its box would be found on the page rather than as
/// the camera sees it: an [`SvgGrf`](super::SvgGrf) is built with
/// [`SvgOptions::erase_under_text`](super::SvgOptions::erase_under_text)
/// `false`, unless the text is screen-aligned.
///
/// # Errors
///
/// - `ErrorCode::Grfer` when a text's up vector and normal do not define a
///   plane; the items before it have been drawn.
/// - Any error `grf` returns.
// C: what astG3DLine, astG3DMark and astG3DText write to the SVG
// (grf3d_log.c:732, 757, 786), for each recorded call in turn.
pub fn project_scene(
    scene: &Scene,
    camera: &Camera,
    window: &Window,
    grf: &mut dyn Grf,
    options: &ProjectOptions,
) -> AstResult<()> {
    let projector = Projector {
        camera,
        window,
        options,
        mm_per_world: scene.mm_per_world(),
    };
    for item in scene.items() {
        match item {
            SceneItem::Polyline(line) => projector.polyline(grf, line)?,
            SceneItem::Markers(marks) => projector.markers(grf, marks)?,
            SceneItem::Text(text) => projector.text(grf, text)?,
        }
    }
    Ok(())
}

struct Projector<'a> {
    camera: &'a Camera,
    window: &'a Window,
    options: &'a ProjectOptions,
    mm_per_world: f64,
}

/// Set an attribute on `grf` for the length of `draw`, then restore it.
fn with_attr(
    grf: &mut dyn Grf,
    attr: GrfAttr,
    prim: GrfPrimitive,
    value: f64,
    draw: impl FnOnce(&mut dyn Grf) -> AstResult<()>,
) -> AstResult<()> {
    let old = grf.attr(attr, Some(value), prim)?;
    let result = draw(grf);
    grf.attr(attr, Some(old), prim)?;
    result
}

impl Projector<'_> {
    /// The graphics coordinates of the screen position `[h, r]`: its
    /// position in the window, 0 to 1 across and up.
    // C: the quotients of SvgX and SvgY (grf3d_log.c:465-472).
    fn graphics(&self, [h, r]: [f32; 2]) -> (f32, f32) {
        let w = self.window;
        (
            (h - w.x1()) / (w.x2() - w.x1()),
            (r - w.y1()) / (w.y2() - w.y1()),
        )
    }

    /// The page offset in pixels from the screen position `a` to `b`.
    // C: dxpx and dypx of SvgText (grf3d_log.c:618-619, 625-626).
    fn pixel_offset(&self, a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
        let w = self.window;
        let dxpx = (b[0] - a[0]) / (w.x2() - w.x1()) * self.options.page_width as f32;
        let dypx = (b[1] - a[1]) / (w.y2() - w.y1()) * self.options.page_height as f32;
        (dxpx, dypx)
    }

    // C: astG3DLine (grf3d_log.c:738-752): nothing for fewer than two
    // points; each point projected singly and dropped if unprojectable.
    // A polyline left with fewer than two projectable points draws nothing
    // here, where C writes an empty `<polyline>`; no reference SVG has one.
    fn polyline(&self, grf: &mut dyn Grf, line: &PolylineItem) -> AstResult<()> {
        if line.x().len() < 2 {
            return Ok(());
        }
        let mut x = Vec::with_capacity(line.x().len());
        let mut y = Vec::with_capacity(line.x().len());
        for ((&px, &py), &pz) in line.x().iter().zip(line.y()).zip(line.z()) {
            if let Some(hr) = self.camera.project([px, py, pz]) {
                let (gx, gy) = self.graphics(hr);
                x.push(gx);
                y.push(gy);
            }
        }
        with_attr(
            grf,
            GrfAttr::Width,
            GrfPrimitive::Line,
            line.width(),
            |grf| {
                with_attr(
                    grf,
                    GrfAttr::Colour,
                    GrfPrimitive::Line,
                    line.colour(),
                    |grf| grf.line(&x, &y),
                )
            },
        )
    }

    // C: astG3DMark (grf3d_log.c:765-774): one marker per projectable
    // point.
    fn markers(&self, grf: &mut dyn Grf, marks: &MarkersItem) -> AstResult<()> {
        with_attr(
            grf,
            GrfAttr::Colour,
            GrfPrimitive::Mark,
            marks.colour(),
            |grf| {
                for ((&px, &py), &pz) in marks.x().iter().zip(marks.y()).zip(marks.z()) {
                    if let Some(hr) = self.camera.project([px, py, pz]) {
                        let (gx, gy) = self.graphics(hr);
                        grf.mark(&[gx], &[gy], marks.marker())?;
                    }
                }
                Ok(())
            },
        )
    }

    // C: SvgText (grf3d_log.c:564-655), with FlipTextAxes (505-561) inline.
    fn text(&self, grf: &mut dyn Grf, item: &TextItem) -> AstResult<()> {
        let reference = item.reference();
        let [mut tx, mut ty, tz] = text_axes("astG3DText", item.up(), item.norm())?;

        // The axes flipped so that the text reads normally from the camera,
        // with the justification changed so that it keeps its place.
        let [mut vjust, mut hjust] = item.just().code();
        let swap_horizontal = |h: u8| match h {
            b'L' => b'R',
            b'R' => b'L',
            other => other,
        };
        let eye = vector_sub(self.camera.eye(), reference);
        // Seen from the back: spun about the up vector. C negates `tz` as
        // well, which nothing reads again.
        if dot_product(tz, eye) < 0.0 {
            tx = tx.map(|v| -v);
            hjust = swap_horizontal(hjust);
        }
        // Seen upside down: spun about the normal. The vertical swap is
        // C's: the baseline and the bottom become the top, and the top the
        // bottom.
        if dot_product(ty, self.camera.up()) < 0.0 {
            ty = ty.map(|v| -v);
            tx = tx.map(|v| -v);
            vjust = match vjust {
                b'B' | b'M' => b'T',
                b'T' => b'M',
                other => other,
            };
            hjust = swap_horizontal(hjust);
        }

        // The reference point, a point one unit along the baseline, and a
        // point one character height up the text.
        let ch = (chr_ht_mm(item.size()) / self.mm_per_world) as f32;
        let p0 = reference;
        let p1 = [
            reference[0] + tx[0],
            reference[1] + tx[1],
            reference[2] + tx[2],
        ];
        let p2 = [
            reference[0] + ty[0] * ch,
            reference[1] + ty[1] * ch,
            reference[2] + ty[2] * ch,
        ];
        let (Some(s0), Some(s1), Some(s2)) = (
            self.camera.project(p0),
            self.camera.project(p1),
            self.camera.project(p2),
        ) else {
            return Ok(());
        };

        // The box blanked first is the text's own, unflipped: the same
        // physical box. One corner the camera cannot project and nothing is
        // drawn.
        if self.options.erase && !self.options.screen_aligned_text {
            let tbox = text_box(
                "astG3DText",
                item.text(),
                reference,
                item.just(),
                item.up(),
                item.norm(),
                item.size(),
                self.mm_per_world,
            )?;
            let mut x = [0.0f32; 4];
            let mut y = [0.0f32; 4];
            for i in 0..4 {
                let Some(hr) = self.camera.project([tbox.x[i], tbox.y[i], tbox.z[i]]) else {
                    return Ok(());
                };
                (x[i], y[i]) = self.graphics(hr);
            }
            grf.fill_polygon(&x, &y)?;
        }

        // The baseline on the page, handed over as the up vector a quarter
        // turn anticlockwise from it in pixels, which turns the text by C's
        // `-atan2(dypx, dxpx)`.
        let (dxpx, dypx) = self.pixel_offset(s0, s1);
        let up = [-dypx, dxpx];

        // The size: the projected character height relative to that of a
        // default character on the 200 mm page at this page height, at least
        // one pixel. Screen-aligned, the character height is taken along the
        // camera's up axis instead, the height the text would have facing
        // the camera at its depth.
        let s_height = if self.options.screen_aligned_text {
            let v = self.camera.up();
            let p3 = [
                reference[0] + v[0] * ch,
                reference[1] + v[1] * ch,
                reference[2] + v[2] * ch,
            ];
            let Some(s3) = self.camera.project(p3) else {
                return Ok(());
            };
            s3
        } else {
            s2
        };
        let (dxpx, dypx) = self.pixel_offset(s0, s_height);
        let proj_px = (dxpx * dxpx + dypx * dypx).sqrt();
        let nominal_px = (DEFAULT_CHR_HT / PAGE_HEIGHT_MM) as f32 * self.options.page_height as f32;
        // C computes the size as `(14.0 * proj) / nominal`; the backend is
        // handed `proj / nominal`, which can differ in the last bit at a
        // `.5` boundary, within the comparator's rule.
        let mut size = f64::from(proj_px) / f64::from(nominal_px);
        if (SVG_FONT_PX * size).round() < 1.0 {
            size = 1.0 / SVG_FONT_PX;
        }

        // C draws its `M` on the alphabetic baseline.
        let vertical = match vjust {
            b'T' => VJust::Top,
            b'B' | b'M' => VJust::Baseline,
            _ => VJust::Centre,
        };
        let horizontal = match hjust {
            b'L' => HJust::Left,
            b'R' => HJust::Right,
            _ => HJust::Centre,
        };
        let just = Justification::new(vertical, horizontal);
        let (gx, gy) = self.graphics(s0);
        with_attr(grf, GrfAttr::Size, GrfPrimitive::Text, size, |grf| {
            with_attr(
                grf,
                GrfAttr::Colour,
                GrfPrimitive::Text,
                item.colour(),
                |grf| grf.text(item.text(), gx, gy, just, up),
            )
        })
    }
}
