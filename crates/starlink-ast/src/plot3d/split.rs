// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The FrameSets of a Plot3D's three planes, and the bookkeeping and edge
//! labelling of the Plots made from them.

use super::{MeasuringGrf3d, Plane, Plot3D, RootCorner};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::{
    CmpFrame, DynFrame, Frame, FrameRef, FrameSet, pick_axes, validate_axis_selection,
};
use crate::mappings::{CmpMap, Composition, DynMapping, Mapping, PermMap, UnitMap};
use crate::plot::{Edge, Plot};
use crate::regions::any_as_region;

/// The FrameSet `fs` with a 3-D base Frame: unchanged if its base Frame has
/// three axes or fewer, else with a new Frame of the first three axes of
/// its base Frame, joined to it by a PermMap that gives the other axes the
/// value 0, as the new base Frame.
// C: Fset3D (plot3d.c:3217) with AST__BASE, the only Frame it is given.
pub(crate) fn fset_3d(fs: FrameSet) -> AstResult<FrameSet> {
    let frm = fs.frame(FrameRef::Base)?;
    let nax = frm.naxes();
    if nax <= 3 {
        return Ok(fs);
    }
    let newfrm = pick(frm, &[0, 1, 2])?;
    // Zero, not bad, for the axes dropped, which the Mapping astPickAxes can
    // return would give the bad value.
    let mut inperm = vec![1_i64, 2, 3];
    inperm.extend(std::iter::repeat_n(-1, nax - 3));
    let map = PermMap::new(&inperm, &[1, 2, 3], &[0.0])?;
    let mut ret = fs;
    let ic = ret.current_index();
    ret.add_frame(FrameRef::Base, Box::new(map), newfrm)?;
    ret.set_base(FrameRef::Current)?;
    ret.set_current(FrameRef::Index(ic))?;
    Ok(ret)
}

/// The three 2-D FrameSets a 3-D FrameSet splits into, one for each plane of
/// the graphics box, in the order XY, XZ, YZ.
///
/// Each has two Frames: the base Frame, of two of the three axes of the base
/// Frame of the 3-D FrameSet, and the current Frame, of two of the three
/// axes of its current Frame.
pub(crate) struct Split {
    /// The XY, XZ and YZ FrameSets.
    pub(crate) fsets: [FrameSet; 3],
    /// For each FrameSet, whether each axis of its current Frame is to be
    /// labelled (1) or not (0).
    pub(crate) label: [[i32; 2]; 3],
    /// For each FrameSet, the 0-based axis of the 3-D current Frame that
    /// each axis of its current Frame is.
    pub(crate) wcs: [[i32; 2]; 3],
    /// The plane spanned by the two connected axes.
    pub(crate) base_plane: Plane,
}

/// The Frame of the 0-based `axes` of `frame`, as `astPickAxes` gives it: a
/// Region of those axes where the Region can form one, the picked axes of
/// the current Frame of a FrameSet, and the picked axes of any other Frame.
// C: astPickAxes is a method of the Frame class, which region.c and
// frameset.c override.
fn pick(frame: &dyn Frame, axes: &[usize]) -> AstResult<DynFrame> {
    if any_as_region(frame.as_any()).is_some() {
        let axes: Vec<i32> = axes.iter().map(|&a| a as i32).collect();
        validate_axis_selection(frame, &axes, "astPickAxes")?;
        return frame.pick_axes_snapshot(&axes);
    }
    if let Some(fs) = frame.as_frameset() {
        return pick(fs.current(), axes);
    }
    let one_based: Vec<usize> = axes.iter().map(|&a| a + 1).collect();
    Ok(pick_axes(frame, &one_based)?.0)
}

/// A FrameSet of the Frame `base` joined to `current` by `map`.
fn two_frame_set(base: DynFrame, map: DynMapping, current: DynFrame) -> AstResult<FrameSet> {
    let mut fs = FrameSet::new(base);
    fs.add_frame(FrameRef::Base, map, current)?;
    Ok(fs)
}

/// Split the 3-D FrameSet `fs`, of class `class`, into the 2-D FrameSets of
/// the three planes of the graphics box.
///
/// One FrameSet is spanned by a pair of base Frame axes that map onto a pair
/// of current Frame axes, both of which it labels. The other two each hold
/// one axis of that pair and the remaining axis, which one of them labels,
/// in a current Frame of the remaining current Frame axis and a copy of the
/// base Frame axis, which is never labelled.
///
/// # Errors
///
/// `ErrorCode::Threedfset` when no pair of base Frame axes maps onto a pair
/// of current Frame axes while the remaining base Frame axis maps onto the
/// remaining current Frame axis.
// C: SplitFrameSet (plot3d.c:6085).
pub(crate) fn split_frameset(fs: &FrameSet, class: &str) -> AstResult<Split> {
    let no_axes = || {
        AstError::new(
            ErrorCode::Threedfset,
            format!("astInitPlot3D(Plot3D): Supplied {class} contains no independent axes."),
        )
    };
    // C reports AST__3DFSET after any error inside the search as well, so
    // its status is that.
    match try_split(fs) {
        Ok(Some(split)) => Ok(split),
        Ok(None) => Err(no_axes()),
        Err(e) => Err(no_axes().with_context(e.message().to_string())),
    }
}

/// The search of `split_frameset`: `None` when no pair of axes is found.
fn try_split(fs: &FrameSet) -> AstResult<Option<Split>> {
    // The simplified base to current Mapping, and the base and current
    // Frames.
    let map = fs.mapping(FrameRef::Base, FrameRef::Current)?;
    let smap = map.simplify()?;
    let cfrm = fs.frame(FrameRef::Current)?;
    let bfrm = fs.frame(FrameRef::Base)?;

    let unit1d = UnitMap::new(1)?;

    // Find a pair of base Frame axes that map onto a pair of current Frame
    // axes, as the sky axes of a spectral cube do, trying each pair in
    // turn.
    for i in 0..3 {
        let axin = [if i < 2 { 0 } else { 1 }, if i == 0 { 1 } else { 2 }];

        // A Mapping from the pair of inputs to a distinct subset of the
        // outputs, which must be a pair.
        let Some((axout, map2d)) = smap.map_split_zero_based(&axin)? else {
            continue;
        };
        if map2d.nout() != 2 {
            continue;
        }

        // A Mapping from the other input to a distinct subset of the
        // outputs, which must be a single one.
        let other_axin = 3 - axin[0] - axin[1];
        let Some((other_axout, map1d)) = smap.map_split_zero_based(&[other_axin])? else {
            continue;
        };
        if map1d.nout() != 1 {
            continue;
        }

        // The paired base and current Frame axes, and the current Frame
        // axis of the other axis.
        let bfrm2d = pick(bfrm, &axin)?;
        let cfrm2d = pick(cfrm, &axout)?;
        let cfrm1d = pick(cfrm, &[other_axout[0]])?;

        // The FrameSet of the pair, both of whose axes are labelled.
        let fset1 = two_frame_set(bfrm2d, map2d, cfrm2d)?;
        let label1 = [1, 1];
        let wcsax1 = [axout[0] as i32, axout[1] as i32];

        // The base Frame axes of the first of the pair and the other axis,
        // in the order xy, xz or yz, with the current Frame axis each is.
        let (axin2, wcsax2) = if i < 2 {
            (
                [axin[0], other_axin],
                [axout[0] as i32, other_axout[0] as i32],
            )
        } else {
            (
                [other_axin, axin[0]],
                [other_axout[0] as i32, axout[0] as i32],
            )
        };
        let bfrm2d = pick(bfrm, &axin2)?;

        // Its current Frame holds the other current Frame axis and a copy of
        // the base Frame axis, in the same order, and its Mapping a UnitMap
        // for the copied axis.
        let dummy = pick(bfrm, &axin[..1])?;
        let cfrm2d: DynFrame = if i < 2 {
            Box::new(CmpFrame::new(dummy, cfrm1d.snapshot())?)
        } else {
            Box::new(CmpFrame::new(cfrm1d.snapshot(), dummy)?)
        };
        let map2d: DynMapping = if i < 2 {
            Box::new(CmpMap::new(
                unit1d.clone_box(),
                map1d.clone(),
                Composition::Parallel,
            )?)
        } else {
            Box::new(CmpMap::new(
                map1d.clone(),
                unit1d.clone_box(),
                Composition::Parallel,
            )?)
        };
        let fset2 = two_frame_set(bfrm2d, map2d, cfrm2d)?;

        // Only the axis that is not the copy is labelled.
        let label2 = if i < 2 { [0, 1] } else { [1, 0] };

        // Likewise for the second of the pair and the other axis.
        let (axin2, wcsax3) = if i == 0 {
            (
                [axin[1], other_axin],
                [axout[1] as i32, other_axout[0] as i32],
            )
        } else {
            (
                [other_axin, axin[1]],
                [other_axout[0] as i32, axout[1] as i32],
            )
        };
        let bfrm2d = pick(bfrm, &axin2)?;
        let dummy = pick(bfrm, &axin[1..])?;
        let cfrm2d: DynFrame = if i == 0 {
            Box::new(CmpFrame::new(dummy, cfrm1d)?)
        } else {
            Box::new(CmpFrame::new(cfrm1d, dummy)?)
        };
        let map2d: DynMapping = if i == 0 {
            Box::new(CmpMap::new(
                unit1d.clone_box(),
                map1d,
                Composition::Parallel,
            )?)
        } else {
            Box::new(CmpMap::new(
                map1d,
                unit1d.clone_box(),
                Composition::Parallel,
            )?)
        };
        let fset3 = two_frame_set(bfrm2d, map2d, cfrm2d)?;

        // Neither of its axes is labelled.
        let label3 = [0, 0];

        // Each FrameSet goes to the plane its base Frame axes span.
        return Ok(Some(match i {
            0 => Split {
                fsets: [fset1, fset2, fset3],
                label: [label1, label2, label3],
                wcs: [wcsax1, wcsax2, wcsax3],
                base_plane: Plane::Xy,
            },
            1 => Split {
                fsets: [fset2, fset1, fset3],
                label: [label2, label1, label3],
                wcs: [wcsax2, wcsax1, wcsax3],
                base_plane: Plane::Xz,
            },
            _ => Split {
                fsets: [fset2, fset3, fset1],
                label: [label2, label3, label1],
                wcs: [wcsax2, wcsax3, wcsax1],
                base_plane: Plane::Yz,
            },
        }));
    }
    Ok(None)
}

/// Set up an inner Plot of a Plot3D: graphics through the Plot3D, no title,
/// and no labels, numbers or units on an axis `label` says is not labelled.
// C: SetPlotAttr (plot3d.c:5919).
pub(crate) fn set_plot_attr(plot: &mut Plot, plane: Plane, label: [i32; 2]) -> AstResult<()> {
    // C takes the plane, which it does not use.
    let _ = plane;
    plot.set_grf(true);
    plot.set_draw_title(false);
    for axis in 1..=2 {
        if label[axis - 1] == 0 {
            plot.set_label_units(axis, false)?;
            plot.set_num_lab(axis, false)?;
            plot.set_text_lab(axis, false)?;
        }
    }
    Ok(())
}

impl Plot3D {
    /// Record, for each world axis, the two Plots that have it and the axis
    /// it is in each, the Plot that labels it first.
    ///
    /// `label` and `wcs` are, for the XY, XZ and YZ Plots, whether each
    /// current Frame axis is labelled, and which 0-based world axis it is
    /// (-1 for none).
    // C: StoreAxisInfo (plot3d.c:6491). Putting the labelling Plot first
    // swaps the Plots but not the axis indices, since C assigns
    // axis_index1 twice instead of swapping it with axis_index2
    // (c-library-quirks.md); a dump records the indices as they are.
    pub(crate) fn store_axis_info(&mut self, label: [[i32; 2]; 3], wcs: [[i32; 2]; 3]) {
        let planes = [Plane::Xy, Plane::Xz, Plane::Yz];
        for axis3d in 0..3 {
            let mut gotfirst = false;
            let mut gotsecond = false;
            for (p, plane) in planes.iter().enumerate() {
                for (axis2d, &w) in wcs[p].iter().enumerate() {
                    if gotsecond {
                        break;
                    }
                    if w == axis3d as i32 {
                        if gotfirst {
                            self.axis_plot[1][axis3d] = plane.code();
                            self.axis_index[1][axis3d] = axis2d as i32;
                            gotsecond = true;
                        } else {
                            self.axis_plot[0][axis3d] = plane.code();
                            self.axis_index[0][axis3d] = axis2d as i32;
                            gotfirst = true;
                        }
                    }
                }
            }
        }

        // The first Plot of each pair is the one that labels the axis.
        for (p, plane) in planes.iter().enumerate() {
            for (&lab, &w) in label[p].iter().zip(&wcs[p]) {
                if lab != 0 {
                    let axis3d = w as usize;
                    if self.axis_plot[0][axis3d] != plane.code() {
                        let temp = self.axis_plot[0][axis3d];
                        self.axis_plot[0][axis3d] = self.axis_plot[1][axis3d];
                        self.axis_plot[1][axis3d] = temp;

                        let temp = self.axis_index[0][axis3d];
                        self.axis_index[0][axis3d] = self.axis_index[1][axis3d];
                        self.axis_index[0][axis3d] = temp;
                    }
                }
            }
        }
    }

    /// The plane of the Plot that labels world axis `axis3d` (0-based).
    ///
    /// # Errors
    ///
    /// `ErrorCode::Inter` when the bookkeeping names no Plot.
    fn axis_plane(&self, axis3d: usize) -> AstResult<Plane> {
        Ok(self.axis_plot(axis3d)?.0)
    }

    /// The plane of the Plot that labels world axis `axis3d` (0-based), and
    /// the 1-based axis of that Plot the bookkeeping gives for it.
    ///
    /// # Errors
    ///
    /// `ErrorCode::Inter` when the bookkeeping names no Plot.
    // C: AxisPlot (plot3d.c:1538).
    pub(super) fn axis_plot(&self, axis3d: usize) -> AstResult<(Plane, usize)> {
        let code = self.axis_plot[0][axis3d];
        let plane = Plane::from_code(code).ok_or_else(|| {
            AstError::new(
                ErrorCode::Inter,
                format!(
                    "AxisPlot(Plot3D): Illegal value {code} for axis3d (internal AST programming \
                     error)."
                ),
            )
        })?;
        Ok((plane, self.axis_index[0][axis3d] as usize + 1))
    }

    /// The edge the Plot of `plane` labels its first axis on by default,
    /// which an invisible grid finds, drawn on the face for the root corner
    /// `corner`.
    // C: astSetC( plot, "Edge(1)", astGetC( plot, "Edge(1)" ) ), astGetEdge
    // and astClearEdge: Plot's GetAttrib gives the default through
    // GetUsedEdge, which draws the grid with Ink cleared through the face's
    // Grf callbacks, so the net effect is that default.
    fn default_edge(&mut self, plane: Plane, corner: RootCorner) -> AstResult<Edge> {
        let mut grf = MeasuringGrf3d::new();
        let mut face = self.face_grf_at(plane, corner, &mut grf);
        Ok(self.plane_mut(plane).used_values(&mut face)?.edge[0])
    }

    /// Move the annotated corner of the graphics box from `old` to `new`:
    /// mirror each inner Plot whose face moves to the other side of the box,
    /// so that it still reads correctly from outside, and set the Edge
    /// attributes of the inner Plots so that each world axis is labelled on
    /// the edges that meet at the new corner.
    // C: ChangeRootCorner (plot3d.c:1880). C also stores the constant
    // coordinate of each face and the corner in each Plot's Grf context;
    // the per-face graphics work those out from the graphics box and the
    // root corner, the new one while the default edges are read.
    pub(crate) fn change_root_corner(&mut self, old: RootCorner, new: RootCorner) -> AstResult<()> {
        let new_corner = new;
        let (old, new) = (old.bits(), new.bits());

        // A corner moved along the x axis mirrors the Plot perpendicular to
        // it, and likewise for y and z.
        if (old & 1) != (new & 1) {
            self.plot_yz.mirror(0)?;
        }
        if (old & 2) != (new & 2) {
            self.plot_xz.mirror(0)?;
        }
        if (old & 4) != (new & 4) {
            self.plot_xy.mirror(0)?;
        }

        // Whether the new corner is at the same limit on the x and y axes,
        // and on the x and z axes.
        let xeqy = ((new & 1) > 0) == ((new & 2) > 0);
        let xeqz = ((new & 1) > 0) == ((new & 4) > 0);

        // With every Edge clear, each reads as the default the Plot would
        // choose.
        for plane in [Plane::Xy, Plane::Xz, Plane::Yz] {
            self.plane_mut(plane).clear_edge(1)?;
            self.plane_mut(plane).clear_edge(2)?;
        }

        // The edge changes to make, as (Plot, axis, edge).
        let mut changes: Vec<(Plane, usize, Edge)> = Vec::new();
        let is_tb = |e: Edge| matches!(e, Edge::Bottom | Edge::Top);
        let is_lr = |e: Edge| matches!(e, Edge::Left | Edge::Right);

        // The world x axis: on the top or bottom edge of the XY Plot as the
        // corner is at the upper or lower y limit, or of the XZ Plot by z.
        let plane = self.axis_plane(0)?;
        let edge = self.default_edge(plane, new_corner)?;
        let upper = if plane == Plane::Xy {
            new & 2 != 0
        } else {
            new & 4 != 0
        };
        let axis = if is_tb(edge) { 1 } else { 2 };
        changes.push((plane, axis, if upper { Edge::Top } else { Edge::Bottom }));

        // The world y axis: on the right or left edge of the XY Plot as the
        // corner is at the same or different limits on x and z, or on the
        // top or bottom edge of the YZ Plot by z.
        let plane = self.axis_plane(1)?;
        let edge = self.default_edge(plane, new_corner)?;
        if plane == Plane::Xy {
            let axis = if is_lr(edge) { 1 } else { 2 };
            changes.push((plane, axis, if xeqz { Edge::Right } else { Edge::Left }));
        } else {
            let axis = if is_tb(edge) { 1 } else { 2 };
            changes.push((
                plane,
                axis,
                if new & 4 != 0 {
                    Edge::Top
                } else {
                    Edge::Bottom
                },
            ));
        }

        // The world z axis: on the left or right edge of the XZ Plot as the
        // corner is at the same or different limits on x and y, or on the
        // right or left edge of the YZ Plot by x and z.
        let plane = self.axis_plane(2)?;
        let edge = self.default_edge(plane, new_corner)?;
        let axis = if is_lr(edge) { 1 } else { 2 };
        if plane == Plane::Xz {
            changes.push((plane, axis, if xeqy { Edge::Left } else { Edge::Right }));
        } else {
            changes.push((plane, axis, if xeqz { Edge::Right } else { Edge::Left }));
        }

        for (plane, axis, edge) in changes {
            self.plane_mut(plane).set_edge(axis, edge)?;
        }

        // The axes left over are ticked on the edges that meet at the new
        // corner.
        let rest = [
            (
                Plane::Xy,
                1,
                if new & 2 != 0 {
                    Edge::Top
                } else {
                    Edge::Bottom
                },
            ),
            (Plane::Xy, 2, if xeqz { Edge::Right } else { Edge::Left }),
            (
                Plane::Xz,
                1,
                if new & 4 != 0 {
                    Edge::Top
                } else {
                    Edge::Bottom
                },
            ),
            (Plane::Xz, 2, if xeqy { Edge::Left } else { Edge::Right }),
            (
                Plane::Yz,
                1,
                if new & 4 != 0 {
                    Edge::Top
                } else {
                    Edge::Bottom
                },
            ),
            (Plane::Yz, 2, if xeqy { Edge::Right } else { Edge::Left }),
        ];
        for (plane, axis, edge) in rest {
            let plot = self.plane_mut(plane);
            if !plot.test_edge(axis)? {
                plot.set_edge(axis, edge)?;
            }
        }
        Ok(())
    }
}

impl Plot3D {
    /// Bring the inner Plots up to date with the Plot3D's FrameSet: split
    /// it again and give each Plot the new current Frame of its plane, then
    /// redo the bookkeeping and the edge labelling for the root corner.
    ///
    /// Frame 2 of each split FrameSet stands for Frame 2 of the Plot of its
    /// plane, as `create_plots` and `split_frameset` make them.
    // C: UpdatePlots (plot3d.c:7089).
    pub(crate) fn update_plots(&mut self) -> AstResult<()> {
        // A FrameSet equivalent to the one the Plot3D was built from: the
        // Plot part's, without the graphics Frame, with its original base
        // Frame. C: astCast( this, dummy_frameset ).
        let mut fset = self.plot.frameset().clone();
        fset.set_base(FrameRef::Index(self.pix_frame))?;
        fset.remove_frame(FrameRef::Index(1))?;

        let split = split_frameset(&fset, "FrameSet")?;
        let planes = [Plane::Xy, Plane::Xz, Plane::Yz];
        for (k, plane) in planes.into_iter().enumerate() {
            let fs = &split.fsets[k];
            let frm = fs.frame(FrameRef::Index(2))?.snapshot();
            let map = fs.mapping(FrameRef::Index(1), FrameRef::Index(2))?;
            // The new Frame becomes the Plot's current Frame, and the old
            // one goes.
            let plot = self.plane_mut(plane);
            plot.add_frame(FrameRef::Index(2), map, frm)?;
            plot.remove_frame(FrameRef::Index(3))?;
            set_plot_attr(plot, plane, split.label[k])?;
        }

        self.store_axis_info(split.label, split.wcs);
        let rootcorner = self.root_corner();
        self.change_root_corner(rootcorner, rootcorner)?;
        self.base_plot = split.base_plane.code();
        Ok(())
    }
}
