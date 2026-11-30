// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Drawing on a Plot3D.
// C: plot3d.c Grid (3546), Border (1598), Text (6789) and Mark (4178), the
// Plot methods a Plot3D overrides to draw; and plot.c RegionOutline
// (24566), which reaches the Plot3D's overrides through the vtab.

use super::face::PartGrf;
use super::{Plane, Plot3D};
use crate::constants::BAD_VALUE;
use crate::coords::PointSet;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::{Frame, FrameRef, FrameSearch};
use crate::grf::{Grf3d, GrfPrimitive, Justification};
use crate::mappings::Mapping;
use crate::plot::text::chr_len;
use crate::plot::{Draw, PlotElement};
use crate::regions::Region;

use super::Limit;

/// Drawing on a [`Plot3D`]: the 3-D counterpart of
/// [`Draw`](crate::plot::Draw), drawing through a 3-D graphics system.
///
/// A Plot3D draws its grid and border on three faces of its graphics box,
/// each through the inner Plot of that face, and its text and markers
/// itself, in the plane its [`norm`](Plot3D::norm) attribute gives.
pub trait Draw3d {
    /// Draw a grid annotating the Plot3D's three world axes on the faces
    /// of its graphics box that meet at the [root corner](Plot3D::root_corner).
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Inter`: drawing the grid is not yet available, and
    ///   nothing is drawn.
    /// - Any error from drawing the inner Plots' grids, or that the backend
    ///   reports.
    #[doc(alias = "astGrid")]
    fn draw_grid(&mut self, grf: &mut dyn Grf3d) -> AstResult<()>;

    /// Draw the border of the regions of valid coordinates on the three
    /// faces of the graphics box that meet at the root corner, as each
    /// inner Plot's [`draw_border`](crate::plot::Draw::draw_border) draws
    /// it, in the style of [`Border`](crate::plot::PlotElement::Border).
    ///
    /// When no face's border meets a position with no valid coordinates,
    /// the three remaining edges of the graphics box, those that meet at
    /// the corner opposite the root corner, are drawn as well.
    ///
    /// Returns whether any face's border met such a position.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Naxin` when the base Frame, or the current Frame, has
    ///   fewer or more than three axes; nothing is drawn.
    /// - `ErrorCode::Grfer` when the backend fails to draw an edge.
    /// - Any error from drawing the inner Plots' borders.
    #[doc(alias = "astBorder")]
    fn draw_border(&mut self, grf: &mut dyn Grf3d) -> AstResult<bool>;

    /// Draw `text` at `pos`, a position in the current Frame, justified
    /// about it by `just`, with its up direction along `up`, a vector in
    /// graphics coordinates, in the style of
    /// [`Strings`](crate::plot::PlotElement::Strings).
    ///
    /// The text lies in the plane through `pos` normal to the Plot3D's
    /// [`norm`](Plot3D::norm) vector. Trailing white space is ignored, and
    /// the text is drawn as it is, with no escape sequences interpreted.
    /// Nothing is drawn where `pos` has no graphics position.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Naxin` when the base Frame is not 3-D.
    /// - `ErrorCode::Ncpin` when `pos` has fewer values than the current
    ///   Frame has axes.
    /// - `ErrorCode::Attin` when the `norm` vector has zero length.
    /// - `ErrorCode::Grfer` when the backend fails to draw the text.
    #[doc(alias = "astText")]
    fn draw_text(
        &mut self,
        grf: &mut dyn Grf3d,
        text: &str,
        pos: &[f64],
        up: [f32; 3],
        just: Justification,
    ) -> AstResult<()>;

    /// Draw a marker of type `marker` at each of `positions`, points in the
    /// current Frame, in the style of
    /// [`Markers`](crate::plot::PlotElement::Markers), each in the plane
    /// normal to the Plot3D's [`norm`](Plot3D::norm) vector.
    ///
    /// Positions with no graphics position are left out; the backend is
    /// called even when none is left.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Naxin` when the base Frame is not 3-D.
    /// - The error transforming `positions` gives when it does not have one
    ///   axis per axis of the current Frame.
    /// - `ErrorCode::Attin` when the `norm` vector has zero length.
    /// - `ErrorCode::Grfer` when the backend fails to draw the markers.
    #[doc(alias = "astMark")]
    fn draw_mark(
        &mut self,
        grf: &mut dyn Grf3d,
        positions: &PointSet,
        marker: i32,
    ) -> AstResult<()>;
}

/// The `AST__NAXIN` error of a method whose base Frame is not 3-D.
fn base_not_3d(method: &str, naxes: usize) -> AstError {
    AstError::new(
        ErrorCode::Naxin,
        format!(
            "{method}(Plot3D): Number of axes ({naxes}) in the base Frame of the supplied \
             Plot3D is invalid - this number should be 3."
        ),
    )
}

/// The `AST__GRFER` error C reports when the backend fails to draw, with the
/// backend's own error as its context.
// C reports it when the backend returns its failure flag; a Grf3d's failure
// is an error that carries its own message, which is kept.
fn graphics_error(method: &str, call: &str, backend: &AstError) -> AstError {
    AstError::new(
        ErrorCode::Grfer,
        format!("{method}(Plot3D): Graphics error in {call}. "),
    )
    .with_context(backend.message())
}

impl Plot3D {
    /// Draw the inner Plot of `plane`'s border on its face.
    fn face_border(&mut self, plane: Plane, grf: &mut dyn Grf3d) -> AstResult<bool> {
        let mut face = self.face_grf(plane, grf);
        self.plane_mut(plane).draw_border(&mut face)
    }

    /// Draw the three edges of the graphics box that meet at the corner
    /// opposite the root corner, x then y then z, stopping at the first
    /// that fails.
    // C: the astG3DLine calls of Border (plot3d.c:1755-1767).
    fn opposite_edges(&self, grf: &mut dyn Grf3d) -> AstResult<()> {
        let corner = self.root_corner();
        let g = &self.gbox;
        let ends = |l: Limit, lo: usize, hi: usize| {
            if l == Limit::Upper {
                (g[lo] as f32, g[hi] as f32)
            } else {
                (g[hi] as f32, g[lo] as f32)
            }
        };
        let (x0, x1) = ends(corner.x, 0, 3);
        let (y0, y1) = ends(corner.y, 1, 4);
        let (z0, z1) = ends(corner.z, 2, 5);
        grf.line(&[x0, x1], &[y0, y0], &[z0, z0])?;
        grf.line(&[x0, x0], &[y0, y1], &[z0, z0])?;
        grf.line(&[x0, x0], &[y0, y0], &[z0, z1])
    }

    /// Draw the outline of `region` in the style of
    /// [`Border`](crate::plot::PlotElement::Border).
    ///
    /// The Region is converted into the Plot3D's current Frame, as
    /// [`convert_to`](crate::frames::FrameSearch::convert_to) converts
    /// between coordinate systems, and its boundary is drawn on the faces
    /// of the graphics box as [`draw_border`](Draw3d::draw_border) draws the
    /// border of a Plot3D whose current Frame is the Region. The Plot3D is
    /// left as it was, except that its
    /// [`Base`](crate::frames::FrameSet::set_base) attribute is marked set,
    /// as the C library leaves it.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Nocnv` when there is no conversion from the Plot3D's
    ///   current Frame to the Region.
    /// - Any error [`draw_border`](Draw3d::draw_border) gives, or that
    ///   adding the Region as a Frame and removing it give.
    #[doc(alias = "astRegionOutline")]
    // C: RegionOutline (plot.c:24566), whose astSetBase, astAddFrame,
    // astBorder, astRemoveFrame and astSetCurrent reach the Plot3D's own.
    pub fn draw_region_outline(
        &mut self,
        grf: &mut dyn Grf3d,
        region: &dyn Region,
    ) -> AstResult<()> {
        let mut frame = region.snapshot();
        let ibase = self.plot.frameset().base_index();
        let cvt = self.convert_to(frame.as_mut(), &[]);
        self.set_base(FrameRef::Index(ibase))?;
        let Some(cvt) = cvt? else {
            return Err(AstError::new(
                ErrorCode::Nocnv,
                format!(
                    "astRegionOutline(Plot3D): Cannot find a mapping from the {}-dimensional \
                     Plot coordinate system ({}) to the {}-dimensional Region coordinate \
                     system ({}).",
                    Mapping::nout(self),
                    Frame::title(self)?,
                    Mapping::nout(region),
                    Frame::title(region)?,
                ),
            ));
        };
        let icurr = self.plot.frameset().current_index();
        let map = cvt.mapping(FrameRef::Base, FrameRef::Current)?;
        self.add_frame(FrameRef::Index(icurr), map, frame)?;
        // C makes no more calls once the border fails, leaving the Region in
        // the Plot3D; the port removes it whether or not the border is drawn,
        // as Plot's does.
        let drawn = self.draw_border(grf);
        self.remove_frame(FrameRef::Current)?;
        self.set_current(FrameRef::Index(icurr))?;
        drawn.map(|_| ())
    }

    /// Set (`set`) or restore the backend style of `element` drawn with
    /// `prim` from the Plot3D's own attributes.
    // C: astGrfAttrs on the Plot3D, which reaches the backend through the
    // Plot part's Attr3D.
    fn part_attrs(
        &mut self,
        grf: &mut dyn Grf3d,
        element: PlotElement,
        set: bool,
        prim: GrfPrimitive,
    ) -> AstResult<()> {
        if set {
            self.plot.begin_drawing();
        }
        self.plot.grf_attrs(&mut PartGrf(grf), element, set, prim)
    }

    /// The graphics positions of `positions`, points in the current Frame.
    // C: astTransform of the inverse of astGetMapping( this, AST__BASE,
    // AST__CURRENT ).
    fn to_graphics(&self, positions: &PointSet) -> AstResult<PointSet> {
        Mapping::transform(self, positions, false)
    }

    /// The Norm vector, refused when it has zero length.
    // C: the astGetNorm calls of Text and Mark, cast to float before the
    // test.
    fn norm_vector(&self, method: &str) -> AstResult<[f32; 3]> {
        let norm = [
            self.norm(1)? as f32,
            self.norm(2)? as f32,
            self.norm(3)? as f32,
        ];
        if norm == [0.0; 3] {
            return Err(AstError::new(
                ErrorCode::Attin,
                format!(
                    "{method}(Plot3D): The vector specified by the Norm attribute has zero \
                     length."
                ),
            ));
        }
        Ok(norm)
    }

    /// The part of `draw_text` between setting and restoring the style.
    fn text_body(
        &mut self,
        grf: &mut dyn Grf3d,
        text: &str,
        pos: &[f64],
        up: [f32; 3],
        just: Justification,
    ) -> AstResult<()> {
        let ncoord = Mapping::nout(self);
        let graph = self.to_graphics(&PointSet::from_rows([&pos[..ncoord]]))?;
        // C: astChrLen, which strips the white space isspace finds.
        let ltext = &text[..chr_len(text)];
        let reference = [graph.axis(0)[0], graph.axis(1)[0], graph.axis(2)[0]];
        if reference.contains(&BAD_VALUE) {
            return Ok(());
        }
        let reference = reference.map(|v| v as f32);
        let norm = self.norm_vector("astText")?;
        grf.text(ltext, reference, just, up, norm)
            .map_err(|e| graphics_error("astText", "astG3DText", &e))
    }

    /// The part of `draw_mark` between setting and restoring the style.
    fn mark_body(
        &mut self,
        grf: &mut dyn Grf3d,
        positions: &PointSet,
        marker: i32,
    ) -> AstResult<()> {
        let graph = self.to_graphics(positions)?;
        let n = graph.npoint();
        let (mut x, mut y, mut z) = (
            Vec::with_capacity(n),
            Vec::with_capacity(n),
            Vec::with_capacity(n),
        );
        for ((&xx, &yy), &zz) in graph.axis(0).iter().zip(graph.axis(1)).zip(graph.axis(2)) {
            if xx != BAD_VALUE && yy != BAD_VALUE && zz != BAD_VALUE {
                x.push(xx as f32);
                y.push(yy as f32);
                z.push(zz as f32);
            }
        }
        let norm = self.norm_vector("astMark")?;
        grf.mark(&x, &y, &z, marker, norm)
            .map_err(|e| graphics_error("astMark", "astG3DMark", &e))
    }
}

impl Draw3d for Plot3D {
    fn draw_grid(&mut self, _grf: &mut dyn Grf3d) -> AstResult<()> {
        Err(AstError::new(
            ErrorCode::Inter,
            "astGrid(Plot3D): drawing the grid is not yet ported.",
        ))
    }

    // C: Border (plot3d.c:1598).
    fn draw_border(&mut self, grf: &mut dyn Grf3d) -> AstResult<bool> {
        // C reports a Frame that is not 3-D, or an inner border or style
        // that fails, and goes on to draw the three edges, which its backend
        // call does not stop on the bad status; the port draws nothing after
        // an error (c-library-quirks.md).
        let nin = Mapping::nin(self);
        if nin != 3 {
            return Err(base_not_3d("astBorder", nin));
        }
        let nout = Mapping::nout(self);
        if nout != 3 {
            return Err(AstError::new(
                ErrorCode::Naxin,
                format!(
                    "astBorder(Plot3D): Number of axes ({nout}) in the current Frame of the \
                     supplied Plot3D is invalid - this number should be 3."
                ),
            ));
        }
        let flag1 = self.face_border(Plane::Xy, grf)?;
        let flag2 = self.face_border(Plane::Xz, grf)?;
        let flag3 = self.face_border(Plane::Yz, grf)?;
        let result = flag1 || flag2 || flag3;
        if !result {
            self.part_attrs(grf, PlotElement::Border, true, GrfPrimitive::Line)?;
            let drawn = self.opposite_edges(grf);
            self.part_attrs(grf, PlotElement::Border, false, GrfPrimitive::Line)?;
            drawn.map_err(|e| graphics_error("astBorder", "astG3DLine", &e))?;
        }
        Ok(result)
    }

    // C: Text (plot3d.c:6789). C's astEscapes(0) bracket keeps the text it
    // is given as it is, which the port does by passing it on unread.
    fn draw_text(
        &mut self,
        grf: &mut dyn Grf3d,
        text: &str,
        pos: &[f64],
        up: [f32; 3],
        just: Justification,
    ) -> AstResult<()> {
        let nin = Mapping::nin(self);
        if nin != 3 {
            return Err(base_not_3d("astText", nin));
        }
        // C reads the current Frame's number of values from pos unchecked.
        let ncoord = Mapping::nout(self);
        if pos.len() < ncoord {
            return Err(AstError::new(
                ErrorCode::Ncpin,
                format!(
                    "astText(Plot3D): {} values given for the position of the text, but the \
                     current Frame has {ncoord} axes.",
                    pos.len()
                ),
            ));
        }
        self.part_attrs(grf, PlotElement::Strings, true, GrfPrimitive::Text)?;
        let result = self.text_body(grf, text, pos, up, just);
        // C's restore is skipped once an error is reported; the port
        // restores the style on every path.
        let restored = self.part_attrs(grf, PlotElement::Strings, false, GrfPrimitive::Text);
        result.and(restored)
    }

    // C: Mark (plot3d.c:4178).
    fn draw_mark(
        &mut self,
        grf: &mut dyn Grf3d,
        positions: &PointSet,
        marker: i32,
    ) -> AstResult<()> {
        let nin = Mapping::nin(self);
        if nin != 3 {
            return Err(base_not_3d("astMark", nin));
        }
        self.part_attrs(grf, PlotElement::Markers, true, GrfPrimitive::Mark)?;
        let result = self.mark_body(grf, positions, marker);
        // As in draw_text, the style is restored on every path.
        let restored = self.part_attrs(grf, PlotElement::Markers, false, GrfPrimitive::Mark);
        result.and(restored)
    }
}
