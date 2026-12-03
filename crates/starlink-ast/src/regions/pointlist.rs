// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! PointList region: a discrete collection of points in a Frame.
//!
//! A [`PointList`] represents a Region which is a collection of discrete
//! points within a coordinate frame. The region interior consists of
//! exactly those positions that coincide with one of the defining points
//! (within the positional uncertainty, if set).
//!
//! When used as a Mapping, a forward transform passes through points that
//! match any defining point, and sets exterior points to
//! [`BAD_VALUE`](crate::constants::BAD_VALUE). The inverse transform is
//! the same.

use crate::coords::{PointSet, Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::{AxisKind, DynFrame, Frame, FrameRef, FrameSet, simplify_frame_via_mapping};
use crate::mappings::helpers::{is_bad, point_has_bad};
use crate::mappings::{DynMapping, Mapping, UnitMap, ViaSimplify};

use super::data::{RegionData, RegionGeometry};
use super::{DynRegion, Region};

/// A collection of points in a Frame.
///
/// A position is inside a PointList if it coincides with one of its points
/// to within the PointList's uncertainty: if it lies strictly inside the
/// uncertainty Region centered on that point.
/// Without an uncertainty set, the default is a Box 1.0E-6 of the size of
/// the box that bounds the points.
/// Points have no volume, so a PointList is all boundary, and its
/// [Closed](Region::is_closed) attribute follows from whether it is
/// negated.
///
/// The points are what [`region_points`](Region::region_points) returns,
/// and [`list_size`](Self::list_size), the ListSize attribute, counts them.
///
/// A Frame attribute set through the PointList changes the coordinate
/// system it is described in; while the PointList is
/// [Adaptive](Region::is_adaptive) its points stay at the same positions.
/// [`with_integrity`](Self::with_integrity) makes any other change to its
/// Frame in the same way.
///
/// # Examples
///
/// ```
/// use starlink_ast::frames::BasicFrameBuilder;
/// use starlink_ast::regions::{PointListBuilder, Region};
///
/// let frame = BasicFrameBuilder::new(2).build().unwrap();
/// let points = vec![vec![1.0, 2.0], vec![3.0, 4.0], vec![5.0, 6.0]];
/// let pl = PointListBuilder::new(frame, points).unwrap().build().unwrap();
///
/// assert!(pl.point_in_region(&[1.0, 2.0]).unwrap());
/// assert!(!pl.point_in_region(&[0.0, 0.0]).unwrap());
/// ```
#[derive(Debug, Clone)]
pub struct PointList {
    /// Shared region data (frameset, defining points, flags).
    pub(crate) data: RegionData,
}

/// Builder for constructing a [`PointList`].
pub struct PointListBuilder {
    frame: DynFrame,
    points: Vec<Vec<f64>>,
    uncertainty: Option<DynRegion>,
}

impl PointListBuilder {
    /// Start a PointList in `frame` holding `points`, each with one value
    /// for each axis of the Frame.
    ///
    /// The PointList takes ownership of `frame`.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Nptin`] if `points` is empty.
    /// - [`ErrorCode::Ncpin`] if a point does not have one value for each
    ///   axis of `frame`.
    // C: astPointSet reports the Nptin, and astInitPointList the Ncpin.
    #[doc(alias = "astPointList")]
    pub fn new(frame: impl Frame + 'static, points: Vec<Vec<f64>>) -> AstResult<Self> {
        Self::from_dyn(Box::new(frame), points)
    }

    /// [`new`](Self::new) for a Frame already boxed.
    // C: `astPointList( frame, pset, unc, ... )` takes any Frame.
    pub(crate) fn from_dyn(frame: DynFrame, points: Vec<Vec<f64>>) -> AstResult<Self> {
        let nin = frame.naxes();

        if points.is_empty() {
            return Err(AstError::new(
                ErrorCode::Nptin,
                "astInitPointSet(PointSet): Number of points (0) is not valid.",
            ));
        }

        if let Some(p) = points.iter().find(|p| p.len() != nin) {
            return Err(AstError::new(
                ErrorCode::Ncpin,
                format!(
                    "astInitPointList(): Bad number of coordinate values ({}).",
                    p.len()
                ),
            )
            .with_context(format!(
                "The {} given requires {nin} coordinate value(s) for each input point.",
                crate::frames::find_frame::frame_class_name(frame.as_ref())
            )));
        }

        Ok(PointListBuilder {
            frame,
            points,
            uncertainty: None,
        })
    }

    /// Give the PointList an uncertainty: a Region that, centered on any of
    /// its points, covers the possible positions of that point.
    ///
    /// [`Region::set_uncertainty`] describes the Regions that can be used,
    /// and [`build`](Self::build) fails as that method does with one that
    /// cannot.
    /// Without one, the PointList uses a default uncertainty 1.0E-6 of the
    /// size of the box that bounds its points.
    /// The uncertainty decides which positions coincide with a point, and is
    /// the tolerance [`overlap`](Region::overlap) uses when it compares
    /// Regions.
    pub fn uncertainty(mut self, unc: DynRegion) -> Self {
        self.uncertainty = Some(unc);
        self
    }

    /// Build the PointList.
    ///
    /// # Errors
    ///
    /// Passes on the error of [`Region::set_uncertainty`] for an
    /// uncertainty given to [`uncertainty`](Self::uncertainty).
    pub fn build(self) -> AstResult<PointList> {
        let data = RegionData::new(self.frame, self.points);
        let mut region = PointList { data };

        // astSetUnc, as C's constructor calls it (region.c:13372).
        if let Some(unc) = self.uncertainty {
            region.set_uncertainty(unc)?;
        }

        Ok(region)
    }
}

// ============================================================================
// Integrity
// ============================================================================

impl PointList {
    /// Make a change to the Frame this PointList represents, keeping the
    /// PointList consistent with it.
    ///
    /// `f` is applied as a Frame attribute set through the PointList is.
    /// While the PointList is [Adaptive](Region::is_adaptive), the change is
    /// made to the Frame it represents, and the PointList is remapped into the
    /// new coordinate system so that it covers the same area.
    /// Otherwise the change is made to both the Frame it represents and the
    /// Frame it was defined in, so the numbers that define it keep their
    /// values.
    /// `f` makes the change to each Frame it is made to, so it may be called
    /// more than once.
    ///
    /// # Errors
    ///
    /// Passes on the error returned by `f`, and the error of remapping the
    /// PointList.
    pub fn with_integrity<F>(&mut self, f: F) -> AstResult<()>
    where
        F: Fn(&mut dyn Frame) -> AstResult<()>,
    {
        super::data::with_region_integrity(self, f)
    }

    /// Permute the axes of this region's current frame.
    pub fn perm_axes(&mut self, perm: &[usize]) -> AstResult<()> {
        self.data.perm_axes(perm)
    }

    /// The ListSize attribute: the number of points in this PointList.
    ///
    /// It is read-only, and fixed when the PointList is made.
    #[doc(alias = "ListSize")]
    pub fn list_size(&self) -> usize {
        self.data.points.len()
    }
}

// ============================================================================
// RegionGeometry implementation
// ============================================================================

impl RegionGeometry for PointList {
    fn region_data(&self) -> &RegionData {
        &self.data
    }

    fn region_data_mut(&mut self) -> &mut RegionData {
        &mut self.data
    }

    fn reg_base_inside(&self, pts: &PointSet) -> AstResult<Vec<bool>> {
        // Faithful port of the uncertainty-driven PointList membership test
        // (pointlist.c:2359). A supplied point is inside the (un-negated)
        // PointList iff it coincides — to within the positional uncertainty —
        // with at least one of the defining points. C negates the base-Frame
        // uncertainty Region, recenters it at each defining point in turn, and
        // transforms the supplied points through it, accumulating a BAD mask
        // wherever a point falls inside a recentered uncertainty. The net raw
        // membership is therefore the OR, over all defining points, of "the
        // supplied point lies inside the *negated* uncertainty's complement"
        // — that is, inside the uncertainty Region under the boundary rule a
        // negated Region applies. Negating flips which side of the boundary
        // belongs to the Region (`region.c` Closed / Negated), so a point
        // exactly on the uncertainty's boundary is outside, and the width must
        // be non-zero for a defining point to match itself at all
        // (`pointlist.c:2495`). Negation of the PointList itself is applied by
        // the `region_transform` caller, so here we return the un-negated
        // membership.
        let npoint = pts.npoint();
        let naxes = self.data.frameset.base().naxes();

        // Base-Frame uncertainty Region (default: a tiny Box centered on the
        // PointList's bounding-box center). Mirrors astGetUncFrm(this,
        // AST__BASE); its current Frame is the PointList's base Frame, so the
        // supplied base-Frame points can be transformed through it directly.
        // C negates it before use (astSetNegated(unc, 1), pointlist.c:2495).
        let mut negated_unc = self.get_unc_frm(FrameRef::Base)?.negated_copy();

        let mut result = vec![false; npoint];
        for def_point in &self.data.points {
            if def_point[..naxes].iter().any(|&v| is_bad(v)) {
                continue;
            }

            // Recenter the uncertainty Region at this defining point
            // (astregcenter(unc, NULL, ptr_base, point, AST__BASE)).
            negated_unc.reg_centre_set(&def_point[..naxes], FrameRef::Base)?;

            // Transform the supplied points through the negated uncertainty:
            // points *outside* it pass through and points inside become BAD,
            // so a BAD point coincides with this defining point. C accumulates
            // the BAD mask across all the defining points and inverts it at the
            // end (pointlist.c:2545-2573); the sense here is the same, one
            // defining point at a time.
            let masked = negated_unc.transform(pts, true)?;
            for (i, r) in result.iter_mut().enumerate() {
                if *r {
                    continue;
                }
                if point_has_bad(&pts.point(i)) {
                    continue;
                }
                if point_has_bad(&masked.point(i)) {
                    *r = true;
                }
            }
        }
        Ok(result)
    }

    /// pointlist.c `RegBaseBox`: on each axis the least and greatest
    /// `ax_distance` of the points from the first, turned back into axis
    /// values with `ax_offset`, so a box on a sky axis wraps where the points
    /// straddle the origin of the longitude.
    fn reg_base_box(&self) -> AstResult<(Vec<f64>, Vec<f64>)> {
        let frm = self.data.frameset.base();
        let Some(first) = self.data.points.first() else {
            return Err(AstError::new(
                ErrorCode::Inter,
                "astRegBaseBox(PointList): The PointList has no points (internal AST \
                 programming error).",
            ));
        };
        let nc = first.len();
        let mut lower = vec![0.0; nc];
        let mut upper = vec![0.0; nc];
        for ic in 0..nc {
            let p0 = first[ic];
            let (mut lb, mut ub) = (0.0, 0.0);
            for point in &self.data.points[1..] {
                let d = frm.ax_distance(ic + 1, p0, point[ic])?;
                if d < lb {
                    lb = d;
                }
                if d > ub {
                    ub = d;
                }
            }
            lower[ic] = frm.ax_offset(ic + 1, p0, lb)?;
            upper[ic] = frm.ax_offset(ic + 1, p0, ub)?;
        }
        Ok((lower, upper))
    }

    fn reg_base_mesh(&self) -> AstResult<Vec<Vec<f64>>> {
        self.data.cached_mesh(|| {
            // For a PointList, the "mesh" (boundary) is just the defining
            // points themselves — they ARE the region boundary.
            Ok(self.data.points.clone())
        })
    }

    /// PointList inherits region.c `GetBounded`: bounded unless negated, or
    /// always in a SkyFrame, where the negation of a finite set is finite.
    fn is_bounded_inner(&self) -> AstResult<bool> {
        Ok(self.data.closed_curve_bounded())
    }

    fn remap_defining_points(&mut self, mapping: &dyn Mapping, forward: bool) -> AstResult<()> {
        let naxes = self.data.points[0].len();
        let pts = PointSet::from_rows(self.data.points.iter().map(|p| p.as_slice()));
        let transformed = mapping.transform(&pts, forward)?;

        let mut new_points = Vec::with_capacity(self.data.points.len());
        for i in 0..self.data.points.len() {
            let p = transformed.point(i);
            new_points.push(p[..naxes].to_vec());
        }
        self.data.points = new_points;
        self.data.invalidate_cache();
        Ok(())
    }
}

// ============================================================================
// Region trait
// ============================================================================

impl Region for PointList {
    fn def_unc_cache(&self) -> Option<&std::cell::RefCell<Option<DynRegion>>> {
        Some(&self.data.def_unc)
    }

    fn explicit_unc(&self) -> Option<&DynRegion> {
        self.data.uncertainty.as_ref()
    }

    fn point_in_region(&self, point: &[f64]) -> AstResult<bool> {
        if point_has_bad(point) {
            return Ok(false);
        }

        // Transform point from current frame to base frame.
        let naxes = self.data.frameset.base().naxes();
        let pts = PointSet::from_rows(std::iter::once(point));
        let base_pts = self.data.frameset.transform(&pts, false)?;
        let base_point = base_pts.point(0);

        if base_point[..naxes].iter().any(|&v| is_bad(v)) {
            return Ok(false);
        }

        // Test raw geometry.
        let inside = self.reg_base_inside_point(&base_point[..naxes])?;

        // Apply negation.
        if self.data.negated {
            Ok(!inside)
        } else {
            Ok(inside)
        }
    }

    fn reg_pins_mask(
        &self,
        pts: &PointSet,
        unc: Option<&dyn Region>,
    ) -> AstResult<(bool, Vec<bool>)> {
        // Faithful port of C PointList RegPins (pointlist.c:1868). The
        // supplied points (`pts`, in this PointList's base Frame) all lie on
        // the boundary iff mutual coverage holds in both directions, within
        // the joint positional uncertainty. C temporarily aliases the current
        // Frame to the base Frame so that its `astTransform` calls treat the
        // supplied base-Frame points as current-Frame points; here we test
        // base-Frame membership directly, which is the same computation.
        let base_frame = self.data.frameset.base();
        let naxes = base_frame.naxes();

        // Direction 1: every supplied point must lie within this (un-negated)
        // PointList — i.e. coincide with one of this PointList's defining
        // points, to within this PointList's own uncertainty. `reg_base_inside`
        // is the raw (un-negated) membership test, matching C's temporary
        // `astSetNegated(this, 0)`. This per-point flag is the boundary mask
        // (pointlist.c:1980-2007). The overall result additionally requires the
        // opposite-direction coverage check below.
        let inside = self.reg_base_inside(pts)?;
        if inside.iter().any(|&b| !b) {
            return Ok((false, inside));
        }

        // Direction 2: build a PointList from the supplied points, using the
        // supplied uncertainty `unc` both as the defining Frame and as the
        // positional uncertainty (C `astPointList(unc, pset, unc)`), then check
        // that every one of this PointList's defining points lies within it.
        // The supplied `unc` is stored verbatim as the new PointList's
        // uncertainty; its negation for the membership test happens inside
        // `reg_base_inside` (matching C's Transform, which negates the
        // uncertainty internally).
        let np = pts.npoint();
        let supplied: Vec<Vec<f64>> = (0..np).map(|i| pts.point(i)[..naxes].to_vec()).collect();

        let pl_frame: DynFrame = match unc {
            Some(u) => u.get_region_frame(),
            None => base_frame.snapshot(),
        };
        let mut data = RegionData::new(pl_frame, supplied);
        data.uncertainty = unc.map(|u| u.clone_region());
        let pl = PointList { data };

        // Transform this PointList's own defining points through `pl`: any that
        // fall outside (BAD) mean this PointList is not fully covered by the
        // supplied points, so they do not all lie on the boundary.
        let def_pts = PointSet::from_rows(self.data.points.iter().map(|p| p.as_slice()));
        let covered = pl.reg_base_inside(&def_pts)?;
        let result = covered.iter().all(|&b| b);
        // `inside` is all-true here (direction 1 passed); it is the mask.
        Ok((result, inside))
    }

    fn negated_copy(&self) -> DynRegion {
        let mut copy = self.clone();
        copy.data.negate();
        Box::new(copy)
    }

    fn negate(&mut self) {
        self.data.negate();
    }

    fn is_negated(&self) -> bool {
        self.data.negated
    }

    fn test_negated(&self) -> bool {
        self.data.negated_set
    }

    fn set_negated_raw(&mut self, negated: bool, set: bool) {
        self.data.negated = negated;
        self.data.negated_set = set;
        self.data.invalidate_cache();
    }

    /// The Closed attribute of a PointList, which ignores the value set:
    /// see [`Region::is_closed`].
    ///
    /// Points have no volume, so a PointList is all boundary: it is closed
    /// when it is not negated, and open when it is.
    // C: pointlist.c:400-421.
    fn is_closed(&self) -> bool {
        !self.data.negated
    }

    fn set_closed(&mut self, closed: bool) {
        self.data.closed = closed;
        self.data.closed_set = true;
        self.data.invalidate_cache();
    }

    fn test_closed(&self) -> bool {
        self.data.closed_set
    }

    fn set_closed_raw(&mut self, closed: bool, set: bool) {
        self.data.closed = closed;
        self.data.closed_set = set;
        self.data.invalidate_cache();
    }

    fn fill_factor(&self) -> f64 {
        self.data.effective_fill_factor()
    }

    fn set_fill_factor(&mut self, factor: f64) -> AstResult<()> {
        self.data.set_fill_factor(factor)
    }

    fn test_fill_factor(&self) -> bool {
        self.data.fill_factor_set
    }

    fn clear_fill_factor(&mut self) {
        self.data.clear_fill_factor();
    }

    fn mesh_size(&self) -> usize {
        self.data.effective_mesh_size()
    }

    fn set_mesh_size(&mut self, size: usize) {
        self.data.set_mesh_size(size);
    }

    fn test_mesh_size(&self) -> bool {
        self.data.mesh_size_set
    }

    fn clear_mesh_size(&mut self) {
        self.data.clear_mesh_size();
    }

    fn is_bounded(&self) -> AstResult<bool> {
        self.is_bounded_inner()
    }

    fn is_adaptive(&self) -> bool {
        self.data.adaptive
    }

    fn test_adaptive(&self) -> bool {
        self.data.adaptive_set
    }

    fn set_adaptive_raw(&mut self, adaptive: bool, set: bool) {
        self.data.adaptive = adaptive;
        self.data.adaptive_set = set;
    }

    fn has_dummy_fs(&self) -> bool {
        self.data.dummy_fs
    }

    fn set_region_fs(&mut self, frame: &dyn Frame) {
        self.data.set_region_fs(frame);
    }

    fn get_region_bounds(&self) -> AstResult<(Vec<f64>, Vec<f64>)> {
        super::region_bounds_current(self)
    }

    fn region_base_box(&self) -> AstResult<(Vec<f64>, Vec<f64>)> {
        self.reg_base_box()
    }

    fn base_mesh(&self) -> AstResult<PointSet> {
        // Check for a cached mesh first.
        {
            let cached = self.data.cached_base_mesh.borrow();
            if let Some(mesh) = cached.as_ref() {
                return Ok(PointSet::from_rows(mesh.iter().map(|p| p.as_slice())));
            }
        }

        // Compute the mesh (just the defining points themselves).
        let mesh = self.reg_base_mesh()?;
        let result = PointSet::from_rows(mesh.iter().map(|p| p.as_slice()));

        // Cache it.
        *self.data.cached_base_mesh.borrow_mut() = Some(mesh);

        Ok(result)
    }

    fn base_grid(&self) -> AstResult<PointSet> {
        crate::regions::data::region_base_grid(self)
    }

    fn base_points(&self) -> AstResult<PointSet> {
        Ok(PointSet::from_rows(
            self.data.points.iter().map(|p| p.as_slice()),
        ))
    }

    fn get_region_frame(&self) -> DynFrame {
        self.data.frameset.current().snapshot()
    }

    fn get_region_frameset(&self) -> FrameSet {
        self.data.frameset.clone()
    }

    fn region_frameset_mut(&mut self) -> &mut FrameSet {
        &mut self.data.frameset
    }

    fn invalidate_region_cache(&self) {
        self.data.invalidate_cache();
    }

    fn store_uncertainty(&mut self, unc: Option<DynRegion>) {
        self.data.uncertainty = unc;
        self.data.invalidate_cache();
    }

    fn test_region_fs(&self) -> bool {
        self.data.region_fs_set
    }

    fn set_region_fs_raw(&mut self, value: bool, set: bool) {
        self.data.region_fs = value;
        self.data.region_fs_set = set;
    }

    fn region_fs_flag(&self) -> bool {
        self.data.region_fs
    }

    fn get_uncertainty(&self) -> Option<DynRegion> {
        self.data.uncertainty.clone()
    }

    fn reg_base_pick_axes(&self, axes: &[usize]) -> AstResult<Option<DynRegion>> {
        // Port of pointlist.c::RegBasePick (pointlist.c:1738): build a
        // PointList spanned by the selected base-Frame axes by slicing each
        // point's coordinates to those axes.
        let bfrm = self.data.frameset.base();
        // C: astPickAxes, whose SubFrame overlays the Frame's attributes,
        // ActiveUnit among them, onto the picked Frame.
        let one_based: Vec<usize> = axes.iter().map(|&a| a + 1).collect();
        let (frm, _) = crate::frames::pick_axes(bfrm, &one_based)?;

        let new_points: Vec<Vec<f64>> = self
            .data
            .points
            .iter()
            .map(|p| axes.iter().map(|&a| p[a]).collect())
            .collect();

        // Select the same axes from the base-Frame uncertainty (if any); drop
        // it if picking does not yield a Region (pointlist.c:1817-1826).
        let unc = match &self.data.uncertainty {
            Some(u) => match super::pick_axes_region(u.as_ref(), axes)? {
                super::PickedAxes::Region(r) => Some(r),
                super::PickedAxes::Frame(_) => None,
            },
            None => None,
        };

        let mut data = RegionData::new(frm, new_points);
        data.uncertainty = unc;
        Ok(Some(Box::new(PointList { data })))
    }

    fn reg_perm_axes(&mut self, perm: &[usize]) -> AstResult<()> {
        self.perm_axes(perm)
    }

    fn region_merge(
        &self,
        other_reg: &dyn Region,
        intfirst: bool,
    ) -> AstResult<Option<DynMapping>> {
        // Faithful port of `pointlist.c::MergePointList` (1205). A PointList
        // only merges with another PointList (other classes handle merging a
        // PointList with themselves). `intfirst` selects the axis order: when
        // true this PointList's axes go first, when false `other`'s go first.
        //
        // Guard (pointlist.c:1289): same Closed, and either both or neither
        // have a defined uncertainty; both must have equal Negated and contain
        // exactly one point.
        let Some(other) = other_reg.as_any().downcast_ref::<PointList>() else {
            return Ok(None);
        };
        if self.is_closed() != other.is_closed()
            || self.data.uncertainty.is_some() != other.data.uncertainty.is_some()
            || self.data.negated != other.data.negated
            || self.data.points.len() != 1
            || other.data.points.len() != 1
        {
            return Ok(None);
        }

        let nax_this = self.naxes();
        let nax_reg = other_reg.naxes();

        // Concatenate the two single points' axis values in the requested
        // order (pointlist.c:1341-1358). The defining points are base-Frame
        // coordinates, so the merged PointList is built on a CmpFrame of the
        // two *base* Frames (pointlist.c:1311-1319) and mapped into the
        // combined current Frame at the end.
        let mut point = Vec::with_capacity(nax_this + nax_reg);
        if intfirst {
            point.extend_from_slice(&self.data.points[0]);
            point.extend_from_slice(&other.data.points[0]);
        } else {
            point.extend_from_slice(&other.data.points[0]);
            point.extend_from_slice(&self.data.points[0]);
        }

        let bfrm_this = self.data.frameset.base().snapshot();
        let bfrm_reg = other_reg.get_region_frameset().base().snapshot();
        let bfrm: DynFrame = if intfirst {
            Box::new(crate::frames::CmpFrame::new(bfrm_this, bfrm_reg)?)
        } else {
            Box::new(crate::frames::CmpFrame::new(bfrm_reg, bfrm_this)?)
        };

        // The two current Frames, combined in the same order
        // (pointlist.c:1398-1406).
        let f_this = self.data.frameset.current().snapshot();
        let f_reg = other_reg.get_region_frame();
        let cfrm: DynFrame = if intfirst {
            Box::new(crate::frames::CmpFrame::new(f_this, f_reg)?)
        } else {
            Box::new(crate::frames::CmpFrame::new(f_reg, f_this)?)
        };

        // The two base->current Mappings, in parallel (pointlist.c:1408-1424).
        let map_this = self
            .data
            .frameset
            .mapping(FrameRef::Base, FrameRef::Current)?;
        let map_reg = other_reg
            .get_region_frameset()
            .mapping(FrameRef::Base, FrameRef::Current)?;
        let bcmap: DynMapping = if intfirst {
            Box::new(crate::mappings::CmpMap::new(
                map_this,
                map_reg,
                crate::mappings::Composition::Parallel,
            )?)
        } else {
            Box::new(crate::mappings::CmpMap::new(
                map_reg,
                map_this,
                crate::mappings::Composition::Parallel,
            )?)
        };

        // Combine the base-Frame uncertainties in the requested order when
        // both are present (pointlist.c:1373-1394).
        let unc = super::merge_util::combine_uncertainties(
            self.data.uncertainty.clone(),
            other_reg.get_uncertainty(),
            intfirst,
        )?;

        let scaling = super::merge_util::MergeScaling {
            msz_this: (
                self.data.effective_mesh_size(),
                self.data.mesh_size_set,
                nax_this,
            ),
            msz_reg: (other.mesh_size(), other.test_mesh_size(), nax_reg),
            fill_this: (self.data.effective_fill_factor(), self.data.fill_factor_set),
            fill_reg: (other.fill_factor(), other.test_fill_factor()),
        };

        super::merge_util::finish_region_merge(
            super::merge_util::MergedRegion::PointList(vec![point]),
            super::merge_util::MergeFrames { bfrm, cfrm, bcmap },
            super::merge_util::MergeOverlay {
                closed: self.data.closed,
                closed_set: self.data.closed_set,
                adaptive: self.data.adaptive,
                adaptive_set: self.data.adaptive_set,
                negated: self.data.negated,
            },
            unc,
            scaling,
        )
        .map(Some)
    }

    fn reg_frame_attrib<'a>(
        &mut self,
        setting: &super::FrameSetting<'a>,
    ) -> AstResult<super::FrameSetting<'a>> {
        super::data::region_frame_attrib(self, setting)
    }

    /// pointlist.c `Mask<X>`: the pixels the points fall in.
    fn mask_data(
        &self,
        map: Option<&dyn Mapping>,
        inside: bool,
        lbnd: &[i64],
        ubnd: &[i64],
        data: super::masking::MaskData<'_>,
    ) -> AstResult<usize> {
        super::masking::pointlist_mask(self, map, inside, lbnd, ubnd, data)
    }

    fn clone_region(&self) -> DynRegion {
        Box::new(self.clone())
    }
}

// ============================================================================
// Frame trait
// ============================================================================

impl Frame for PointList {
    region_frame_attrs!();

    fn naxes(&self) -> usize {
        self.data.frameset.current().naxes()
    }

    // Mirrors C `Region::MatchAxesX` (region.c:6413): the axes of the
    // current Frame of the Region's FrameSet are matched.
    fn match_axes_x(&self, frm1: &dyn Frame) -> AstResult<Vec<i32>> {
        self.data.frameset.current().match_axes_x(frm1)
    }

    // Mirrors C `Region::Match` (region.c:6214): the current Frame of the
    // Region's FrameSet is matched, through `astMatch` and so with its
    // cast retry.
    fn match_template(
        &self,
        target: &dyn Frame,
        match_sub: bool,
    ) -> AstResult<Option<crate::frames::find_frame::MatchResult>> {
        crate::frames::find_frame::match_with_subclass(
            self.data.frameset.current(),
            target,
            match_sub,
        )
    }

    fn primary_frame(&self, axis: usize) -> (&dyn Frame, usize) {
        self.data.frameset.current().primary_frame(axis)
    }

    fn format(&self, axis: usize, value: f64) -> AstResult<String> {
        self.data.frameset.current().format(axis, value)
    }

    fn unformat(&self, axis: usize, text: &str) -> AstResult<(f64, usize)> {
        self.data.frameset.current().unformat(axis, text)
    }

    fn distance(&self, a: &[f64], b: &[f64]) -> AstResult<f64> {
        self.data.frameset.current().distance(a, b)
    }

    fn angle(&self, a: &[f64], b: &[f64], c: &[f64]) -> AstResult<f64> {
        self.data.frameset.current().angle(a, b, c)
    }

    fn offset(&self, from: &[f64], to: &[f64], dist: f64) -> AstResult<Vec<f64>> {
        self.data.frameset.current().offset(from, to, dist)
    }

    fn norm(&self, coords: &mut [f64]) -> AstResult<()> {
        self.data.frameset.current().norm(coords)
    }

    // A Region's axes are its encapsulated current Frame's axes. Mirrors
    // C `Region::AxDistance` / `AxOffset` / `AxNorm` (region.c:1457, 1610,
    // 1536), which all forward to that Frame.
    fn get_axis(&self, axis: usize) -> AxisKind {
        self.data.frameset.current().get_axis(axis)
    }

    /// region.c `RemoveRegions`: a Region becomes its Frame.
    fn frame_without_regions(&self) -> Option<DynFrame> {
        Some(self.get_region_frame())
    }

    fn snapshot(&self) -> DynFrame {
        Box::new(self.clone())
    }

    // C has one `Simplify` slot, so a Region simplifies through its Mapping
    // side and the caller keeps the result because it is still a Frame
    // (`astIsAFrame`, `cmpframe.c:9024`).
    fn simplify_frame(&self) -> AstResult<Option<DynFrame>> {
        simplify_frame_via_mapping(self)
    }

    fn map_from(&self, previous: &dyn Frame) -> AstResult<DynMapping> {
        self.data.frameset.current().map_from(previous)
    }
}

// ============================================================================
// Mapping trait
// ============================================================================

impl Mapping for PointList {
    fn mapping_flags(&self) -> &crate::mappings::MappingFlags {
        &self.data.mapping_flags
    }

    fn mapping_flags_mut(&mut self) -> &mut crate::mappings::MappingFlags {
        &mut self.data.mapping_flags
    }

    // A Region is a Frame, which C's frame.c `GetIsLinear` reports as
    // linear.
    fn is_linear(&self) -> bool {
        true
    }

    /// region.c `RemoveRegions`: a Region becomes its Frame, which as a
    /// Mapping is a UnitMap with its number of axes.
    fn mapping_without_regions(&self) -> Option<crate::mappings::DynMapping> {
        Some(Box::new(crate::mappings::UnitMap::within_limit(self.nin())))
    }

    // region.c `ReportPoints`: the current Frame formats the values.
    fn report_points(&self, _forward: bool, inp: &PointSet, out: &PointSet) {
        let frame = self.data.frameset.current();
        crate::mappings::report::write_report(&crate::frames::frame_report_lines(
            frame, frame, inp, out,
        ));
    }

    region_mapping_ident!();
    region_mapping_map_split!();

    // C's `Frame` overrides `astDoNotSimplify` to zero (frame.c:3511-3554): a
    // set `Ident` is a user label on a coordinate system, not a request to keep
    // a Mapping intact, so a named Frame is still simplified.
    fn do_not_simplify(&self) -> bool {
        false
    }

    fn nin(&self) -> usize {
        self.data.frameset.current().naxes()
    }

    fn nout(&self) -> usize {
        self.data.frameset.current().naxes()
    }

    fn is_inverted(&self) -> bool {
        false
    }

    fn invert_orientation(&mut self) {
        // A Region's forward and inverse transforms are identical (membership
        // is direction-independent), so inverting has no effect on behavior.
    }

    fn transform(&self, pts: &PointSet, forward: bool) -> AstResult<PointSet> {
        crate::mappings::validate_transform(self, pts, forward, None)?;
        super::data::region_transform(self, pts)
    }

    fn transform_into(
        &self,
        pts: Points<'_>,
        forward: bool,
        mut out: PointsMut<'_>,
    ) -> AstResult<()> {
        crate::mappings::validate_transform_into(self, &pts, forward, Some(&out))?;
        let result = self.transform(&PointSet::from_points(&pts), forward)?;
        out.copy_from(&result.as_points());
        Ok(())
    }

    fn simplified(&self, _gate: ViaSimplify) -> AstResult<(DynMapping, bool)> {
        // Invoke the parent Region simplify first (pointlist.c:2228); it
        // simplifies the encapsulated FrameSet and any explicit uncertainty.
        // All further work is done on the returned copy.
        let parent = self.parent_region_simplify()?;
        let new_owned;
        let this: &PointList = match &parent {
            Some(p) => {
                new_owned = p
                    .as_ref()
                    .as_any()
                    .downcast_ref::<PointList>()
                    .expect("parent_region_simplify preserves the Region class")
                    .clone();
                &new_owned
            }
            None => self,
        };
        let simpler = parent.is_some();

        let map = this
            .data
            .frameset
            .mapping(FrameRef::Base, FrameRef::Current)?;
        if map.as_any().is::<UnitMap>() {
            // C's `else` at pointlist.c:2280 — `result = astClone( this )`.
            if !simpler {
                return Ok((self.clone_box(), false));
            }
            let mut result = this.clone_region();
            result.reg_overlay(self, true)?;
            return Ok((result.clone_box(), true));
        }
        // Transform defining points to current frame.
        let pts = PointSet::from_rows(this.data.points.iter().map(|p| p.as_slice()));
        let transformed = map.transform(&pts, true)?;
        let current_frame = this.data.frameset.current().snapshot();
        let naxes = current_frame.naxes();
        let new_points: Vec<Vec<f64>> = (0..this.data.points.len())
            .map(|i| transformed.point(i)[..naxes].to_vec())
            .collect();
        // C hands the constructor the uncertainty in the *current* Frame
        // (pointlist.c:2254-2257), and the constructor's SetUnc maps it into the
        // new PointList's base Frame and re-centers it on the first point. The
        // `reg_overlay` below then clears it again when the supplied Region had
        // no uncertainty of its own.
        let unc = this.get_unc_frm(FrameRef::Current)?;
        let data = RegionData::new(current_frame, new_points);
        let mut result: DynRegion = Box::new(PointList { data });
        result.set_uncertainty(unc)?;
        result.reg_overlay(self, true)?;
        // Reaching here means the base->current Mapping was not a UnitMap, which
        // is where C sets `simpler = 1` unconditionally (pointlist.c:2258).
        Ok((result.clone_box(), true))
    }

    fn rate(&self, at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, at, ax1, ax2)?;
        crate::mappings::rate::numeric_rate(self, at, ax1, ax2)
    }

    // region.c `Equal`, which this class does not extend.
    fn equal(&self, other: &dyn Mapping) -> bool {
        super::data::region_equal(self, other).is_some()
    }

    fn try_merge(
        &self,
        other: &dyn Mapping,
        series: bool,
        self_inv: bool,
        other_inv: bool,
    ) -> Option<DynMapping> {
        // Parallel merge only (series of two Regions is not a Region). The
        // direct pairwise path always has `self` as the lower-index (left)
        // component, so this PointList's axes go first (`intfirst = 1`). The
        // nominate loop reaches the lower-neighbor (`intfirst = 0`) case via
        // `Region::region_merge`, not through `try_merge`.
        if series || self_inv || other_inv {
            return None;
        }
        let other_reg: &dyn Region = super::as_region(other)?;
        // `try_merge` has no way to report an error; a simplification merges
        // two Regions through `region_map_merge`, which passes one up.
        Region::region_merge(self, other_reg, true).ok().flatten()
    }

    fn map_merge(
        &self,
        ctx: &mut crate::mappings::simplify::MergeCtx,
        where_: usize,
        series: bool,
    ) -> Option<usize> {
        crate::mappings::simplify::region_map_merge(self, ctx, where_, series)
    }

    fn clone_box(&self) -> DynMapping {
        Box::new(self.clone())
    }
}
