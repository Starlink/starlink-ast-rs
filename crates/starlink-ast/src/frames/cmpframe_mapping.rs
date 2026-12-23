// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A CmpFrame as a Mapping.
//!
//! A CmpFrame transforms points as the parallel combination of its two
//! components, each taken as a Mapping by [`frame_as_component_mapping`]: a
//! Region masks positions outside it, a CmpFrame is itself, a FrameSet (a
//! Plot included) applies its Mapping from its base to its current Frame, and
//! any other Frame passes positions through unchanged. Its inverse
//! transformation applies each component's inverse, and it has no direction
//! of its own, so inverting it changes nothing.
//
// C: every Frame is a Mapping, whose `Transform` (frame.c) is that of a
// UnitMap of its axes; CmpFrame overrides `Transform` (cmpframe.c:10145),
// `Simplify` (cmpframe.c:9210) and `RemoveRegions` (cmpframe.c:7786), and
// inherits `MapSplit` (frame.c:7153), `Rate` (mapping.c) and `GetIsLinear`
// from Frame. FrameSet overrides `Transform` (frameset.c:11328) to apply its
// base-to-current Mapping. In this port only FrameSet, Plot, the Regions and
// CmpFrame are Mappings, so a plain Frame in a component slot is replaced by
// the UnitMap C's Frame transforms as.

use crate::coords::{PointSet, Points, PointsMut};
use crate::error::AstResult;
use crate::mappings::helpers::{BadRule, Checked, Propagate};
use crate::mappings::{
    CmpMap, Composition, DynMapping, Mapping, MappingFlags, PermMap, QuadFit, UnitMap, ViaSimplify,
};

use super::{CmpFrame, Frame};

/// `frame` as a Mapping, as it transforms inside a CmpFrame or on a path
/// through a FrameSet: a Region, a CmpFrame and a FrameSet (a Plot or Plot3D included)
/// are themselves, and any other Frame is a UnitMap with its number of axes.
// C: a Frame is a Mapping in C. A FrameSet's `Transform` applies its
// base-to-current Mapping (frameset.c:11328), and a plain Frame's applies
// `astUnitMap( astGetNaxes( this ) )` (frame.c:11907).
pub(crate) fn frame_as_component_mapping(frame: &dyn Frame) -> AstResult<DynMapping> {
    if let Some(region) = crate::regions::any_as_region(frame.as_any()) {
        return Ok(region.clone_box());
    }
    if let Some(cf) = frame.as_any().downcast_ref::<CmpFrame>() {
        return Ok(Box::new(cf.clone()));
    }
    if let Some(plot) = frame.as_any().downcast_ref::<crate::plot::Plot>() {
        return Ok(Box::new(plot.clone()));
    }
    if let Some(p3d) = frame.as_any().downcast_ref::<crate::plot3d::Plot3D>() {
        return Ok(Box::new(p3d.clone()));
    }
    if let Some(fs) = frame.as_frameset() {
        return Ok(Box::new(fs.clone()));
    }
    Ok(Box::new(UnitMap::new(frame.naxes())?))
}

impl CmpFrame {
    /// Transform through the Mapping [`CmpFrame::as_cmpmap`] gives, under the
    /// bad-value rule `R`: [`Checked`] for [`Mapping::transform_into`],
    /// [`Propagate`] for [`Mapping::transform_into_nan`].
    fn transform_under<R: BadRule>(
        &self,
        pts: Points<'_>,
        forward: bool,
        out: PointsMut<'_>,
    ) -> AstResult<()> {
        crate::mappings::validate_transform_into(self, &pts, forward, Some(&out))?;
        R::transform(&*self.as_cmpmap()?, pts, forward, out)
    }

    /// The Mapping this CmpFrame transforms as: its two components in
    /// parallel, between a PermMap from its axes to the components' axes and
    /// that PermMap's inverse when its axes are permuted.
    // C: cmpframe.c `Transform` (10145), with C's construction order: the
    // parallel CmpMap, then the PermMap in series before it, then the
    // inverted PermMap in series after.
    pub(crate) fn as_cmpmap(&self) -> AstResult<DynMapping> {
        let mut map: DynMapping = Box::new(CmpMap::new(
            frame_as_component_mapping(self.frame1())?,
            frame_as_component_mapping(self.frame2())?,
            Composition::Parallel,
        )?);
        let perm = self.perm();
        if perm.iter().enumerate().any(|(i, &p)| p != i) {
            // C's `inperm` is the CmpFrame's permutation, indexed by external
            // axis, and `outperm` its inverse; PermMap numbers axes from 1.
            let naxes = perm.len();
            let inperm: Vec<i64> = perm.iter().map(|&p| p as i64 + 1).collect();
            let mut outperm = vec![0_i64; naxes];
            for (i, &p) in perm.iter().enumerate() {
                outperm[p] = i as i64 + 1;
            }
            let mut pmap = PermMap::new(&inperm, &outperm, &[])?;
            let map2: DynMapping = Box::new(CmpMap::new(
                Box::new(pmap.clone()),
                map,
                Composition::Series,
            )?);
            pmap.invert();
            map = Box::new(CmpMap::new(map2, Box::new(pmap), Composition::Series)?);
        }
        Ok(map)
    }
}

impl Mapping for CmpFrame {
    // The attribute strings of this class are its Frame chain's, so that it
    // answers the same held as a Mapping or as a Frame.
    #[cfg(feature = "attribute-strings")]
    fn map_attr_vset(&mut self, assignments: &[String], text: &str) -> AstResult<()> {
        Frame::attr_vset(self, assignments, text)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_set(&mut self, setting: &str) -> AstResult<()> {
        Frame::attr_set(self, setting)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_get(&self, name: &str) -> AstResult<String> {
        Frame::attr_get(self, name)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_test(&self, name: &str) -> AstResult<bool> {
        Frame::attr_test(self, name)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_clear_list(&mut self, names: &str) -> AstResult<()> {
        Frame::attr_clear_list(self, names)
    }

    #[cfg(feature = "attribute-strings")]
    fn map_attr_clear(&mut self, name: &str) -> AstResult<()> {
        Frame::attr_clear(self, name)
    }

    fn mapping_flags(&self) -> &MappingFlags {
        &self.mapping_flags
    }

    fn mapping_flags_mut(&mut self) -> &mut MappingFlags {
        &mut self.mapping_flags
    }

    // Ident and ID are the Frame's own, so the two views of one CmpFrame
    // agree. The Frame-side setters cannot fail for a CmpFrame.
    fn ident(&self) -> &str {
        Frame::ident(self)
    }

    fn set_ident(&mut self, ident: &str) {
        let _ = Frame::set_ident(self, ident);
    }

    fn clear_ident(&mut self) {
        let _ = Frame::clear_ident(self);
    }

    fn test_ident(&self) -> bool {
        Frame::test_ident(self)
    }

    fn id(&self) -> &str {
        Frame::id(self)
    }

    fn set_id(&mut self, id: &str) {
        let _ = Frame::set_id(self, id);
    }

    fn clear_id(&mut self) {
        let _ = Frame::clear_id(self);
    }

    fn test_id(&self) -> bool {
        Frame::test_id(self)
    }

    // C's `Frame` overrides `astDoNotSimplify` to zero (frame.c:3511-3554): a
    // set `Ident` is a user label on a coordinate system, not a request to keep
    // a Mapping intact, so a named Frame is still simplified.
    fn do_not_simplify(&self) -> bool {
        false
    }

    // A Frame is linear (frame.c `GetIsLinear`).
    fn is_linear(&self) -> bool {
        true
    }

    fn nin(&self) -> usize {
        self.naxes()
    }

    fn nout(&self) -> usize {
        self.naxes()
    }

    fn is_inverted(&self) -> bool {
        false
    }

    fn invert_orientation(&mut self) {
        // C's CmpFrame `Transform` (cmpframe.c:10145) never reads its own
        // Invert flag, so inverting has no effect on its behavior.
    }

    fn has_forward(&self) -> bool {
        true
    }

    fn has_inverse(&self) -> bool {
        true
    }

    // C passes `forward` on to `astTransform` (cmpframe.c:10271), which
    // matters for a FrameSet component: its inverse is its Mapping's inverse.
    fn transform(&self, pts: &PointSet, forward: bool) -> AstResult<PointSet> {
        crate::mappings::validate_transform(self, pts, forward, None)?;
        self.as_cmpmap()?.transform(pts, forward)
    }

    // As `transform`.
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

    // C: cmpframe.c `Simplify` (9210), which `simplify_frame` ports.
    fn simplified(&self, _gate: ViaSimplify) -> AstResult<(DynMapping, bool)> {
        if let Some(new) = self.simplify_frame()?
            && let Some(cf) = new.as_any().downcast_ref::<CmpFrame>()
        {
            return Ok((Box::new(cf.clone()), true));
        }
        Ok((self.clone_box(), false))
    }

    // Neither frame.c nor cmpframe.c installs `Rate`, so a CmpFrame's is
    // mapping.c's numerical differentiation of its `Transform`.
    fn rate(&self, at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, at, ax1, ax2)?;
        crate::mappings::rate::numeric_rate(self, at, ax1, ax2)
    }

    fn quad_approx(
        &self,
        lbnd: [f64; 2],
        ubnd: [f64; 2],
        nx: usize,
        ny: usize,
    ) -> AstResult<QuadFit> {
        self.as_cmpmap()?.quad_approx(lbnd, ubnd, nx, ny)
    }

    // cmpframe.c `Equal`.
    fn equal(&self, other: &dyn Mapping) -> bool {
        other
            .as_any()
            .downcast_ref::<CmpFrame>()
            .is_some_and(|that| Frame::equal(self, that))
    }

    // C: frame.c `MapSplit` (7153), which CmpFrame inherits: the picked
    // axes' Frame is the Mapping, and its outputs are the inputs given.
    fn map_split_zero_based(
        &self,
        in_axes: &[usize],
    ) -> AstResult<Option<(Vec<usize>, DynMapping)>> {
        let one_based: Vec<usize> = in_axes.iter().map(|&a| a.wrapping_add(1)).collect();
        let (picked, _) = super::pick_axes(self, &one_based)?;
        Ok(Some((
            in_axes.to_vec(),
            frame_as_component_mapping(picked.as_ref())?,
        )))
    }

    // C: cmpframe.c `RemoveRegions` (7786), which the Frame-side
    // `frame_without_regions` ports.
    fn mapping_without_regions(&self) -> Option<DynMapping> {
        let new = Frame::frame_without_regions(self)?;
        let cf = new.as_any().downcast_ref::<CmpFrame>()?;
        Some(Box::new(cf.clone()))
    }

    fn clone_box(&self) -> DynMapping {
        Box::new(self.clone())
    }
}
