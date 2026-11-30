// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Drawing on a Plot3D.
// C: plot3d.c Grid (3546), Border (1598), Text (6789) and Mark (4178), the
// Plot methods a Plot3D overrides to draw; and plot.c RegionOutline
// (24566), which reaches the Plot3D's overrides through the vtab.

#[cfg(feature = "attribute-strings")]
use super::MeasuringGrf3d;
use super::face::PartGrf;
use super::{Plane, Plot3D};
use crate::constants::BAD_VALUE;
use crate::coords::PointSet;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::{Frame, FrameRef, FrameSearch};
use crate::grf::{Grf3d, GrfPrimitive, Justification};
use crate::mappings::Mapping;
#[cfg(feature = "attribute-strings")]
use crate::plot::UsedState;
use crate::plot::text::chr_len;
use crate::plot::{Draw, Edge, Labelling, Plot, PlotElement};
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
    /// The grid of the face that shows two world axes is drawn first, as
    /// its inner Plot's [`draw_grid`](crate::plot::Draw::draw_grid) draws
    /// it; each of the two other faces then draws its grid with its ticks
    /// at the positions the first face drew along the edge they share, so
    /// that the grid lines meet across the edge. Ticks the first face drew
    /// inside its plotting area are not handed on, and the face beside it
    /// then finds its own. Each face is labelled round its edges, unless the
    /// Plot3D's [`force_exterior`](Plot3D::force_exterior) has been given a
    /// value or the face's Plot labels inside its plotting area.
    ///
    /// # Errors
    ///
    /// - Any error from drawing the inner Plots' grids, or that the backend
    ///   reports; the grid stops at the face that fails.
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

/// The 2-D world axis an inner Plot labels on its graphics axis 0, from
/// the edge on which it labels its first world axis.
// C: the strcmp of astGetC( plot, "Edge(1)" ) with "bottom" and "top"
// (plot3d.c:3642-3646).
fn edge_world_axis(edge: Edge) -> usize {
    if matches!(edge, Edge::Bottom | Edge::Top) {
        0
    } else {
        1
    }
}

/// One coordinate, 0 or 1, of a 2-D position.
fn coord(p: (f64, f64), axis: usize) -> f64 {
    if axis == 0 { p.0 } else { p.1 }
}

/// Whether every good position of `ticks` has the same value on the 2-D
/// graphics axis `axis`, as ticks along an edge perpendicular to it do; true
/// when fewer than two are good.
// C: TicksOnEdge (plot3d.c:2988).
fn ticks_on_edge(ticks: &[(f64, f64)], axis: usize) -> bool {
    let mut first = None;
    for &p in ticks {
        let v = coord(p, axis);
        if v == BAD_VALUE {
            continue;
        }
        match first {
            None => first = Some(v),
            // C's tolerance (plot3d.c:3052).
            Some(f) if (v - f).abs() > 1.0E-6 * (1.0 + f64::abs(f)) => return false,
            Some(_) => {}
        }
    }
    true
}

/// `ticks`, graphics positions of the ticks `plot` drew along one edge,
/// with a tick added before the first and after the last, each outside the
/// plotting area, so that the curves of the other axis drawn from them span
/// the whole plot.
// C: ExtendTicks (plot3d.c:3062).
fn extend_ticks(plot: &Plot, ticks: &[(f64, f64)]) -> AstResult<Vec<(f64, f64)>> {
    // The axis that varies along the ticks is the one with the larger
    // range of good values. C reports each axis with no good value and goes
    // on; the port returns the reports together.
    let mut range = [0.0; 2];
    let mut error: Option<AstError> = None;
    for (axis, r) in range.iter_mut().enumerate() {
        let (mut lo, mut hi) = (f64::MAX, -f64::MAX);
        for &p in ticks {
            let v = coord(p, axis);
            if v != BAD_VALUE {
                hi = hi.max(v);
                lo = lo.min(v);
            }
        }
        if lo != f64::MAX {
            *r = hi - lo;
        } else {
            // The text, typos included, is C's.
            let msg = format!(
                "ExtendTicks{{Plot3D): no good ticks on axis {axis} (internal AST prgramming \
                 error)."
            );
            error = Some(match error {
                None => AstError::new(ErrorCode::Inter, msg),
                Some(e) => e.with_context(msg),
            });
        }
    }
    if let Some(e) = error {
        return Err(e);
    }
    let axis = if range[0] > range[1] { 0 } else { 1 };
    let [xlo, xhi, ylo, yhi] = plot.graphics_bounds();
    let (lo, hi) = if axis == 0 { (xlo, xhi) } else { (ylo, yhi) };
    // C's margin (plot3d.c:3188).
    let delta = 0.2 * (hi - lo);
    // C compares the first two ticks (plot3d.c:3190); with one tick it reads
    // the value after it in its tick buffer, whatever that holds. The port
    // takes a single tick as increasing.
    let increasing = ticks.len() < 2 || coord(ticks[0], axis) < coord(ticks[1], axis);
    let (start, end) = if increasing {
        (lo - delta, hi + delta)
    } else {
        (hi + delta, lo - delta)
    };
    let other = 1 - axis;
    let point = |a: f64, b: f64| if axis == 0 { (a, b) } else { (b, a) };
    let mut out = Vec::with_capacity(ticks.len() + 2);
    out.push(point(start, coord(ticks[0], other)));
    out.extend_from_slice(ticks);
    out.push(point(end, coord(ticks[ticks.len() - 1], other)));
    Ok(out)
}

/// The world coordinates, on the 2-D world axis `axis`, of the graphics
/// positions `ticks` of `plot`.
// C: astTransform( plot, ticks, 1, NULL ), the Plot's own Mapping.
fn world_ticks(plot: &Plot, ticks: &[(f64, f64)], axis: usize) -> AstResult<Vec<f64>> {
    let graph = PointSet::from_rows(ticks.iter().map(|&(a, b)| [a, b]));
    Ok(Mapping::transform(plot, &graph, true)?.axis(axis).to_vec())
}

impl Plot3D {
    /// Draw the grid of `plane`'s inner Plot on its face, labelled round
    /// its edges unless the Plot3D's `force_exterior` is set or the Plot
    /// labels inside the plotting area.
    // C: GridExterior (plot3d.c:2921). The decision reads the Plot3D's own
    // ForceExterior test and the inner Plot's Labelling value. C's comment
    // says the inner Plot's ForceExterior is restored even after an error,
    // but its setters do nothing on bad status; the port restores it on
    // every path (c-library-quirks.md). `ink` is the Ink that C's Plot3D
    // passes on to every inner Plot (plot3d.c:7448).
    fn grid_exterior(&mut self, plane: Plane, grf: &mut dyn Grf3d, ink: bool) -> AstResult<()> {
        let forced = !self.plot.test_force_exterior()
            && self.plane(plane).labelling() == Labelling::Exterior;
        let mut face = self.face_grf(plane, grf);
        let plot = self.plane_mut(plane);
        let old_set = plot.test_force_exterior();
        let old_value = plot.force_exterior();
        if forced {
            plot.set_force_exterior(true);
        }
        plot.begin_drawing();
        let drawn = plot.grid_impl(&mut face, ink);
        if forced {
            if old_set {
                plot.set_force_exterior(old_value);
            } else {
                plot.clear_force_exterior();
            }
        }
        drawn
    }

    /// Draw the grid of `plane`, a plane that shares one graphics axis with
    /// the base plane, after handing it the ticks the base plane drew on
    /// its 2-D world axis `base_wax2d` along that shared edge.
    ///
    /// `edge_axis` is the base plane's graphics axis that is constant along
    /// the shared edge, `new_gaxis` the graphics axis of `plane` along it,
    /// and `gcon` the constant value of the third graphics axis over the
    /// base plane.
    // C: the two blocks of Grid that follow the base plane's grid
    // (plot3d.c:3640-3734 with edge_axis 1, and 3756-3846 with edge_axis 0),
    // which differ only in the base plane's axis that is constant.
    #[allow(clippy::too_many_arguments)]
    fn neighbour_grid(
        &mut self,
        grf: &mut dyn Grf3d,
        ink: bool,
        base: Plane,
        plane: Plane,
        new_gaxis: usize,
        base_wax2d: usize,
        edge_axis: usize,
        gcon: f64,
    ) -> AstResult<()> {
        let baseplot = self.plane(base);
        // The major ticks are handed on only if they lie on the shared edge;
        // ticks drawn inside the base plane are not, and the plane then finds
        // its own.
        let major = baseplot
            .drawn_ticks(base_wax2d, true)?
            .filter(|t| ticks_on_edge(t, edge_axis));
        let mut major = match major {
            Some(t) => Some(extend_ticks(baseplot, &t)?),
            None => None,
        };
        let mut minor = baseplot.drawn_ticks(base_wax2d, false)?;

        // The constant coordinate of the ticks becomes the new plane's
        // (plot3d.c:3685-3688 and 3797-3800).
        if let (Some(maj), Some(min)) = (major.as_mut(), minor.as_mut()) {
            for p in maj.iter_mut().chain(min.iter_mut()) {
                if edge_axis == 1 {
                    p.1 = gcon;
                } else {
                    p.0 = gcon;
                }
            }
        }
        // C: astPermPoints when new_gaxis != 0 (first block) or != 1
        // (second block).
        if new_gaxis != 1 - edge_axis {
            for list in [major.as_mut(), minor.as_mut()].into_iter().flatten() {
                for p in list.iter_mut() {
                    *p = (p.1, p.0);
                }
            }
        }

        let plot = self.plane(plane);
        let wcs_major = major
            .as_deref()
            .map(|t| world_ticks(plot, t, new_gaxis))
            .transpose()?;
        let wcs_minor = minor
            .as_deref()
            .map(|t| world_ticks(plot, t, new_gaxis))
            .transpose()?;
        // The 2-D world axis of the new plane whose ticks these are: the
        // one labelled on its graphics axis new_gaxis (plot3d.c:3705-3714).
        // An unset edge is found by an invisible grid drawn through the
        // caller's backend, as C's read through the Plot's callbacks is.
        let mut face = self.face_grf(plane, grf);
        let mut new_wax2d = edge_world_axis(self.plane_mut(plane).used_edge_with(0, &mut face)?);
        if new_gaxis == 1 {
            new_wax2d = 1 - new_wax2d;
        }
        if let (Some(maj), Some(min)) = (&wcs_major, &wcs_minor) {
            self.plane_mut(plane).set_tick_values(new_wax2d, maj, min)?;
        }
        let drawn = self.grid_exterior(plane, grf, ink);
        // C's clearing call does nothing once the grid has failed, leaving
        // the values stored; the port clears them on every path
        // (c-library-quirks.md).
        let cleared = self.plane_mut(plane).set_tick_values(new_wax2d, &[], &[]);
        drawn.and(cleared)
    }
}

impl Plot3D {
    /// The grid on the three faces, drawn if `ink`.
    // C: Grid (plot3d.c:3546). C checks no axis counts and sets no style of
    // its own.
    fn grid_3d(&mut self, grf: &mut dyn Grf3d, ink: bool) -> AstResult<()> {
        let base = Plane::from_code(self.base_plot).ok_or_else(|| {
            AstError::new(
                ErrorCode::Inter,
                "astGrid(Plot3D): The Plot3D has no base plane (internal AST programming \
                 error).",
            )
        })?;
        self.grid_exterior(base, grf, ink)?;

        // The plane that shares the base plane's first graphics axis, and
        // the constant value of the third graphics axis over the base plane
        // (plot3d.c:3620-3635).
        let corner = self.root_corner();
        let upper = |l: Limit| l == Limit::Upper;
        let (plane, new_gaxis, gcon) = match base {
            Plane::Xy => (Plane::Xz, 0, self.gbox[if upper(corner.z) { 5 } else { 2 }]),
            Plane::Xz => (Plane::Xy, 0, self.gbox[if upper(corner.y) { 4 } else { 1 }]),
            Plane::Yz => (Plane::Xy, 1, self.gbox[if upper(corner.x) { 3 } else { 0 }]),
        };
        // The 2-D world axis labelled on the base plane's graphics axis 0,
        // its bottom or top edge (plot3d.c:3642-3646).
        let mut face = self.face_grf(base, grf);
        let base_wax2d = edge_world_axis(self.plane_mut(base).used_edge_with(0, &mut face)?);
        self.neighbour_grid(grf, ink, base, plane, new_gaxis, base_wax2d, 1, gcon)?;

        // The plane that shares the base plane's second graphics axis, with
        // the same constant value (plot3d.c:3740-3758).
        let (plane, new_gaxis) = match base {
            Plane::Xy => (Plane::Yz, 0),
            Plane::Xz => (Plane::Yz, 1),
            Plane::Yz => (Plane::Xz, 1),
        };
        self.neighbour_grid(grf, ink, base, plane, new_gaxis, 1 - base_wax2d, 0, gcon)
    }

    /// The values the Plot part records, after an invisible grid of a copy
    /// of the Plot3D measured through [`MeasuringGrf3d`].
    // C: the GetUsed* functions of a Plot3D (plot.c:1272 and 1437):
    // astSetInk reaches every inner Plot (plot3d.c:7448), astGrid is the
    // Plot3D's Grid, and the values read are the Plot part's u* components,
    // which that grid does not record, so they keep the unset values
    // astInitPlot gave them. C draws on the Plot3D itself; a copy leaves it
    // as it was, as for a Plot (attributes/plot.rs).
    #[cfg(feature = "attribute-strings")]
    pub(crate) fn used_state(&self) -> AstResult<UsedState> {
        let mut copy = self.clone();
        copy.grid_3d(&mut MeasuringGrf3d::new(), false)?;
        Ok(copy.plot.used.clone())
    }
}

impl Draw3d for Plot3D {
    fn draw_grid(&mut self, grf: &mut dyn Grf3d) -> AstResult<()> {
        self.grid_3d(grf, true)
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
