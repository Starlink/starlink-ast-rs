// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! NullRegion: a boundless region within a Frame.
//!
//! A NullRegion represents a region with no bounds. When not negated,
//! it contains no points. When negated, it represents the entire
//! coordinate system (all points are inside).

use crate::constants::BAD_VALUE;
use crate::coords::{PointSet, Points, PointsMut};
use crate::error::AstResult;
use crate::frames::{AxisKind, DynFrame, Frame, FrameRef, FrameSet, simplify_frame_via_mapping};
use crate::mappings::helpers::{BadRule, Checked, Propagate};
use crate::mappings::{Composition, DynMapping, Mapping, UnitMap, ViaSimplify};

use super::data::{RegionData, RegionGeometry};
use super::{DynRegion, Overlap, Region};

/// A Region with no boundary.
///
/// A NullRegion that is not [negated](Region::is_negated) contains no
/// points; a negated one is infinite, containing every point in the
/// coordinate system.
/// As a Mapping, a negated NullRegion passes every point through unchanged,
/// and one that is not negated makes every value [`BAD_VALUE`].
///
/// A NullRegion has no defining points, so
/// [`region_points`](Region::region_points) returns none.
/// Its default uncertainty is zero: a [`Circle`](super::Circle) of zero
/// radius at the origin.
/// It has no attributes or methods beyond those of every [`Region`].
///
/// A Frame attribute set through the NullRegion changes the coordinate
/// system it is described in, as for any Region;
/// [`with_integrity`](Self::with_integrity) makes any other change to its
/// Frame in the same way.
///
/// # Examples
///
/// ```
/// use starlink_ast::frames::BasicFrameBuilder;
/// use starlink_ast::regions::{NullRegionBuilder, Region};
///
/// let frame = BasicFrameBuilder::new(2).build()?;
/// let mut null = NullRegionBuilder::new(frame).build()?;
/// assert!(!null.point_in_region(&[0.0, 0.0])?);
/// null.negate();
/// assert!(null.point_in_region(&[0.0, 0.0])?);
/// # Ok::<(), starlink_ast::error::AstError>(())
/// ```
#[derive(Debug, Clone)]
pub struct NullRegion {
    /// Shared region data (frameset, defining points, flags).
    pub(crate) data: RegionData,
}

/// Builder for constructing a [`NullRegion`].
pub struct NullRegionBuilder {
    frame: DynFrame,
    uncertainty: Option<DynRegion>,
}

impl NullRegionBuilder {
    /// Start a NullRegion in `frame`.
    ///
    /// The NullRegion takes ownership of `frame`.
    #[doc(alias = "astNullRegion")]
    pub fn new(frame: impl Frame + 'static) -> Self {
        NullRegionBuilder {
            frame: Box::new(frame),
            uncertainty: None,
        }
    }

    /// [`new`](Self::new) for a Frame already boxed.
    pub fn from_dyn(frame: DynFrame) -> Self {
        NullRegionBuilder {
            frame,
            uncertainty: None,
        }
    }

    /// Give the NullRegion an uncertainty: a Region that, centered on any
    /// point in the Frame, covers the possible positions of that point.
    ///
    /// [`Region::set_uncertainty`] describes the Regions that can be used,
    /// and [`build`](Self::build) fails as that method does with one that
    /// cannot.
    /// Without one, the uncertainty is zero.
    pub fn uncertainty(mut self, unc: DynRegion) -> Self {
        self.uncertainty = Some(unc);
        self
    }

    /// Build the NullRegion.
    ///
    /// # Errors
    ///
    /// Passes on the error of [`Region::set_uncertainty`] for an
    /// uncertainty given to [`uncertainty`](Self::uncertainty).
    pub fn build(self) -> AstResult<NullRegion> {
        // NullRegion has no defining points.
        let points = Vec::new();
        let data = RegionData::new(self.frame, points);
        let mut region = NullRegion { data };

        // astSetUnc, as C's constructor calls it (region.c:13372). A NullRegion
        // has no defining points, so C's re-center step is skipped there too
        // (`if( this->points )`, region.c:10871-10876); the remap, the
        // negate-if-unbounded and the RegionFS tag all still apply.
        if let Some(unc) = self.uncertainty {
            region.set_uncertainty(unc)?;
        }

        Ok(region)
    }
}

// ============================================================================
// Integrity
// ============================================================================

impl NullRegion {
    /// Make a change to the Frame this NullRegion represents, keeping the
    /// NullRegion consistent with it.
    ///
    /// `f` is applied as a Frame attribute set through the NullRegion is.
    /// While the NullRegion is [Adaptive](Region::is_adaptive), the change is
    /// made to the Frame it represents, and the NullRegion is remapped into the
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
    /// NullRegion.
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
}

// ============================================================================
// RegionGeometry implementation
// ============================================================================

impl RegionGeometry for NullRegion {
    fn region_data(&self) -> &RegionData {
        &self.data
    }

    fn region_data_mut(&mut self) -> &mut RegionData {
        &mut self.data
    }

    fn reg_base_inside(&self, pts: &PointSet) -> AstResult<Vec<bool>> {
        // NullRegion (un-negated) contains no points at all.
        Ok(vec![false; pts.npoint()])
    }

    fn reg_base_box(&self) -> AstResult<(Vec<f64>, Vec<f64>)> {
        // An upper bound below the lower bound is how a Region reports that it
        // contains no points (nullregion.c:961).
        let naxes = self.data.frameset.base().naxes();
        Ok((vec![1.0; naxes], vec![-1.0; naxes]))
    }

    fn reg_base_mesh(&self) -> AstResult<Vec<Vec<f64>>> {
        // NullRegion has no boundary, so the mesh is empty.
        Ok(Vec::new())
    }

    fn is_bounded_inner(&self) -> AstResult<bool> {
        // NullRegion does not override the base Region GetBounded
        // (nullregion.c has no Bounded logic), so it inherits the base rule
        // (region.c:3358): bounded unless negated, and always bounded within a
        // SkyFrame. An un-negated NullRegion (the empty set) is therefore
        // bounded; its negated form (the whole coordinate system) is not.
        Ok(self.data.closed_curve_bounded())
    }

    fn remap_defining_points(&mut self, _mapping: &dyn Mapping, _forward: bool) -> AstResult<()> {
        // No defining points to remap.
        Ok(())
    }
}

// ============================================================================
// Region trait
// ============================================================================

impl Region for NullRegion {
    fn def_unc_cache(&self) -> Option<&std::cell::RefCell<Option<DynRegion>>> {
        Some(&self.data.def_unc)
    }

    fn explicit_unc(&self) -> Option<&DynRegion> {
        self.data.uncertainty.as_ref()
    }

    fn point_in_region(&self, point: &[f64]) -> AstResult<bool> {
        // A point is inside when `transform` leaves it good: an un-negated
        // NullRegion contains nothing, and a negated one passes every point
        // through as given, so a point with a BAD axis stays outside.
        Ok(self.data.negated && !crate::mappings::helpers::point_has_bad(point))
    }

    // nullregion.c `Overlap`: its own `OverlapX` with the arguments
    // swapped, whatever the class of the other Region.
    fn overlap(&self, that: &dyn Region) -> AstResult<Overlap> {
        super::overlap::null_region_overlap_x(that, self)
    }

    /// nullregion.c `OverlapX`.
    fn overlap_x(&self, this: &dyn Region) -> AstResult<Overlap> {
        super::overlap::null_region_overlap_x(self, this)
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

    fn is_closed(&self) -> bool {
        self.data.closed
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

    fn region_base_box(&self) -> AstResult<(Vec<f64>, Vec<f64>)> {
        self.reg_base_box()
    }

    fn get_region_bounds(&self) -> AstResult<(Vec<f64>, Vec<f64>)> {
        // C overrides the base-class method rather than inheriting it
        // (nullregion.c:1203): a NullRegion has no boundary to transform into
        // the current Frame, so the same empty-extent bounds are returned
        // whatever the base->current Mapping is, one for each current Frame
        // axis.
        let naxes = self.data.frameset.current().naxes();
        Ok((vec![1.0; naxes], vec![-1.0; naxes]))
    }

    fn base_mesh(&self) -> AstResult<PointSet> {
        // NullRegion has no boundary mesh. Return a single-point PointSet
        // with BAD_VALUE on all axes (matching C behavior).
        let naxes = self.data.frameset.base().naxes();
        let bad_point = vec![BAD_VALUE; naxes];
        Ok(PointSet::from_rows(std::iter::once(bad_point.as_slice())))
    }

    fn base_grid(&self) -> AstResult<PointSet> {
        crate::regions::data::region_base_grid(self)
    }

    fn base_points(&self) -> AstResult<PointSet> {
        // No defining points.
        let naxes = self.data.frameset.base().naxes();
        Ok(PointSet::zeros(0, naxes))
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

    fn get_def_unc(&self) -> AstResult<DynRegion> {
        // Port of nullregion.c::GetDefUnc (nullregion.c:170): the default
        // uncertainty is a zero-radius Circle centered on the origin of the
        // base Frame, not the base-class bounding box.
        let bfrm = self.data.frameset.base().snapshot();
        let n = bfrm.naxes();
        let circle = super::CircleBuilder::from_dyn(bfrm, vec![0.0; n])?
            .radius(0.0)
            .build()?;
        Ok(Box::new(circle))
    }

    fn reg_base_pick_axes(&self, axes: &[usize]) -> AstResult<Option<DynRegion>> {
        // Port of nullregion.c::RegBasePick (nullregion.c:1106): rebuild a
        // NullRegion on the picked base Frame. NullRegion has no defining
        // points; the negation flag is copied later by reg_overlay.
        let bfrm = self.data.frameset.base();
        // C: astPickAxes, whose SubFrame overlays the Frame's attributes,
        // ActiveUnit among them, onto the picked Frame.
        let one_based: Vec<usize> = axes.iter().map(|&a| a + 1).collect();
        let (frm, _) = crate::frames::pick_axes(bfrm, &one_based)?;

        // Select the same axes from the base-Frame uncertainty (if any); drop
        // it if picking does not yield a Region (nullregion.c:1174-1183).
        let unc = match &self.data.uncertainty {
            Some(u) => match super::pick_axes_region(u.as_ref(), axes)? {
                super::PickedAxes::Region(r) => Some(r),
                super::PickedAxes::Frame(_) => None,
            },
            None => None,
        };

        let mut data = RegionData::new(frm, Vec::new());
        data.uncertainty = unc;
        Ok(Some(Box::new(NullRegion { data })))
    }

    fn reg_perm_axes(&mut self, perm: &[usize]) -> AstResult<()> {
        self.perm_axes(perm)
    }

    fn region_merge(
        &self,
        other_reg: &dyn Region,
        intfirst: bool,
    ) -> AstResult<Option<DynMapping>> {
        // Faithful port of `nullregion.c::MergeNullRegion` (571). A NullRegion
        // only merges with another NullRegion (other classes handle merging a
        // NullRegion with themselves). `intfirst` selects the axis order.
        //
        // Guard (nullregion.c:645, 672): the same Closed, either both or
        // neither with a defined uncertainty, and equal Negated.
        let Some(other) = other_reg.as_any().downcast_ref::<NullRegion>() else {
            return Ok(None);
        };
        if self.is_closed() != other.is_closed()
            || self.test_unc() != other.test_unc()
            || self.data.negated != other.data.negated
        {
            return Ok(None);
        }

        // The merged Region is built on a CmpFrame of the two *base* Frames
        // and mapped into the current Frames at the end (nullregion.c:652-661).
        let bfrm_this = self.data.frameset.base().snapshot();
        let bfrm_reg = other_reg.get_region_frameset().base().snapshot();
        let bfrm = if intfirst {
            crate::frames::CmpFrame::new(bfrm_this, bfrm_reg)?
        } else {
            crate::frames::CmpFrame::new(bfrm_reg, bfrm_this)?
        };

        // NullRegion has no defining points.
        let mut new = NullRegion {
            data: RegionData::new(Box::new(bfrm), Vec::new()),
        };

        // Propagate the supplied Region's attributes (nullregion.c:675). C
        // overlays from `this` alone, not from a combination of the two, and
        // asks for the uncertainty to be cleared so the one installed below is
        // the only one.
        new.reg_overlay(self, true)?;

        // Ensure Negated is set correctly (nullregion.c:678-682): set when
        // true, cleared otherwise. The guard above already requires the two
        // to agree.
        new.data.negated = self.data.negated;
        new.data.negated_set = self.data.negated;

        // When both supplied Regions have an uncertainty, the merged Region's
        // uncertainty is a Prism of the two base-Frame uncertainties,
        // simplified, installed through astSetUnc (nullregion.c:685-705).
        if self.test_unc() && other.test_unc() {
            let unc_this = self.get_unc_frm(FrameRef::Base)?;
            let unc_reg = other_reg.get_unc_frm(FrameRef::Base)?;
            let (first, second) = if intfirst {
                (unc_this, unc_reg)
            } else {
                (unc_reg, unc_this)
            };
            let bunc = super::PrismBuilder::from_dyn(first, second).and_then(|b| b.build())?;
            let sbunc = <dyn Mapping>::simplify(&bunc)?;
            let Some(sbunc) = super::merge_util::mapping_into_region(sbunc) else {
                return Ok(None);
            };
            new.set_uncertainty(sbunc)?;
        }

        // The current Frames, combined in the same order (nullregion.c:713-721).
        let cfrm_this = self.data.frameset.current().snapshot();
        let cfrm_reg = other_reg.get_region_frame();
        let cfrm = if intfirst {
            crate::frames::CmpFrame::new(cfrm_this, cfrm_reg)?
        } else {
            crate::frames::CmpFrame::new(cfrm_reg, cfrm_this)?
        };

        // The two base->current Mappings, in parallel (nullregion.c:724-735).
        let map_this = self
            .data
            .frameset
            .mapping(FrameRef::Base, FrameRef::Current)?;
        let map_reg = other_reg
            .get_region_frameset()
            .mapping(FrameRef::Base, FrameRef::Current)?;
        let bcmap = if intfirst {
            crate::mappings::CmpMap::new(map_this, map_reg, Composition::Parallel)?
        } else {
            crate::mappings::CmpMap::new(map_reg, map_this, Composition::Parallel)?
        };

        // Map the merged Region into the new current Frame (nullregion.c:738).
        let mut result = new.reg_map_region(&bcmap, &cfrm)?;

        // FillFactor product and MeshSize ratio scaling, applied to the mapped
        // result as C applies them (nullregion.c:740-776).
        let scaling = super::merge_util::MergeScaling {
            msz_this: (
                self.data.effective_mesh_size(),
                self.data.mesh_size_set,
                self.naxes(),
            ),
            msz_reg: (other.mesh_size(), other.test_mesh_size(), other.naxes()),
            fill_this: (self.data.effective_fill_factor(), self.data.fill_factor_set),
            fill_reg: (other.fill_factor(), other.test_fill_factor()),
        };
        super::merge_util::apply_merge_scaling_to(result.as_mut(), &scaling)?;

        // A Region is a Mapping; the sibling-trait port needs the upcast
        // written down.
        Ok(Some(result.as_dyn_mapping().clone_box()))
    }

    fn reg_frame_attrib<'a>(
        &mut self,
        setting: &super::FrameSetting<'a>,
    ) -> AstResult<super::FrameSetting<'a>> {
        super::data::region_frame_attrib(self, setting)
    }

    /// nullregion.c `RegMesh`: a NullRegion has no boundary to mesh.
    fn reg_mesh(&self) -> AstResult<PointSet> {
        Err(crate::error::AstError::new(
            crate::error::ErrorCode::Inter,
            "astRegMesh(NullRegion): The NullRegion class does not implement the \
             astRegMesh method inherited from the Region class (internal AST \
             programming error).",
        ))
    }

    fn clone_region(&self) -> DynRegion {
        Box::new(self.clone())
    }
}

// ============================================================================
// Frame trait — delegate to encapsulated FrameSet's current frame
// ============================================================================

impl Frame for NullRegion {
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
// Mapping trait — delegate to region_transform
// ============================================================================

impl NullRegion {
    /// The transformation, under the bad-value rule `R`: [`Checked`] for
    /// [`Mapping::transform_into`], [`Propagate`] for
    /// [`Mapping::transform_into_nan`].
    // nullregion.c `Transform`: the parent Transform, Frame's, copies the
    // points unchanged, which a negated NullRegion keeps, as it contains
    // every point; an un-negated one contains none, so every value is BAD.
    // Neither looks at the FrameSet.
    fn transform_under<R: BadRule>(
        &self,
        pts: Points<'_>,
        forward: bool,
        mut out: PointsMut<'_>,
    ) -> AstResult<()> {
        crate::mappings::validate_transform_into(self, &pts, forward, Some(&out))?;
        for (axis, input) in out.axes_iter_mut().zip(pts.axis_slices()) {
            let axis = &mut axis[..input.len()];
            if self.data.negated {
                for (o, &v) in axis.iter_mut().zip(*input) {
                    *o = if R::CHECKS && v.is_nan() { R::BAD } else { v };
                }
            } else {
                axis.fill(R::BAD);
            }
        }
        Ok(())
    }
}

impl Mapping for NullRegion {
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

    fn transform_into(&self, pts: Points<'_>, forward: bool, out: PointsMut<'_>) -> AstResult<()> {
        self.transform_under::<Checked>(pts, forward, out)
    }

    fn transform_into_nan(
        &self,
        pts: Points<'_>,
        forward: bool,
        out: PointsMut<'_>,
    ) -> AstResult<()> {
        self.transform_under::<Propagate>(pts, forward, out)
    }

    fn simplified(&self, _gate: ViaSimplify) -> AstResult<(DynMapping, bool)> {
        // Invoke the parent Region simplify first (nullregion.c:1376); it
        // simplifies the encapsulated FrameSet and any explicit uncertainty.
        // All further work is done on the returned copy.
        let parent = self.parent_region_simplify()?;
        let new_owned;
        let new: &NullRegion = match &parent {
            Some(p) => {
                new_owned = p
                    .as_ref()
                    .as_any()
                    .downcast_ref::<NullRegion>()
                    .expect("parent_region_simplify preserves the Region class")
                    .clone();
                &new_owned
            }
            None => self,
        };

        // Test the base->current Mapping of the parent-simplified Region
        // (nullregion.c:1379). A UnitMap means no geometric change is possible.
        let map = new
            .data
            .frameset
            .mapping(FrameRef::Base, FrameRef::Current)?;
        let simpler = parent.is_some();

        let mut result: DynRegion = if map.as_any().is::<UnitMap>() {
            new.clone_region()
        } else {
            // Build a NullRegion on the parent-simplified current Frame,
            // carrying the parent's uncertainty (nullregion.c:1386-1389).
            let current_frame = new.data.frameset.current().snapshot();
            let mut data = RegionData::new(current_frame, Vec::new());
            data.negated = new.data.negated;
            data.negated_set = new.data.negated_set;
            data.closed = new.data.closed;
            data.closed_set = new.data.closed_set;
            data.mesh_size = new.data.mesh_size;
            data.mesh_size_set = new.data.mesh_size_set;
            data.fill_factor = new.data.fill_factor;
            data.fill_factor_set = new.data.fill_factor_set;
            data.adaptive = new.data.adaptive;
            data.adaptive_set = new.data.adaptive_set;
            let mut region = NullRegion { data };
            // C reads the uncertainty with `astGetUnc( new, 0 )`, which yields
            // the *current*-Frame uncertainty and nothing at all when none was
            // ever assigned (nullregion.c:1388, region.c:3889-3893). The
            // constructor's SetUnc then maps it into the rebuilt NullRegion's
            // base Frame.
            if new.test_unc() {
                let unc = new.get_unc_frm(FrameRef::Current)?;
                region.set_uncertainty(unc)?;
            }
            Box::new(region)
        };

        // If any simplification occurred (FrameSet/uncertainty changed, or the
        // Mapping was not a UnitMap), overlay the original Region's attributes
        // and clear a fitted uncertainty if the original had none
        // (nullregion.c:1400). Otherwise keep the original.
        // C has no `simpler` flag here: it tests `result != this_mapping`
        // directly (nullregion.c:1400), which holds for the fresh NullRegion of
        // the non-UnitMap branch and for a parent simplify that changed
        // something. `None` is C's remaining case, where `result` is the
        // supplied pointer.
        let changed = simpler || !map.as_any().is::<UnitMap>();
        if changed {
            result.reg_overlay(self, true)?;
            Ok((result.clone_box(), true))
        } else {
            Ok((self.clone_box(), false))
        }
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
        // component, so this NullRegion's axes go first (`intfirst = 1`). The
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::{BasicFrameBuilder, FrameRef};
    use crate::mappings::PermMap;

    /// The bounds have one element for each current Frame axis, which a
    /// NullRegion whose FrameSet maps two base axes to one current axis
    /// needs.
    #[test]
    fn bounds_have_an_element_for_each_current_axis() {
        let mut null = NullRegionBuilder::new(BasicFrameBuilder::new(2).build().unwrap())
            .build()
            .unwrap();
        let map = PermMap::new(&[1, -1], &[1], &[0.0]).unwrap();
        null.data
            .frameset
            .add_frame(
                FrameRef::Base,
                Box::new(map),
                Box::new(BasicFrameBuilder::new(1).build().unwrap()),
            )
            .unwrap();
        let (lbnd, ubnd) = null.get_region_bounds().unwrap();
        assert_eq!((lbnd, ubnd), (vec![1.0], vec![-1.0]));
    }
}
