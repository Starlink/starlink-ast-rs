// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! SwitchMap: a Mapping that encapsulates a set of alternate Mappings.
//!
//! See [`SwitchMap`].

use std::fmt;

use crate::constants::BAD_VALUE;
use crate::coords::{PointSet, Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::helpers::{BadRule, Checked, Propagate};

use super::{DynMapping, Mapping, UnitMap};
use crate::mappings::SimplifiedRecord;

/// Set a Mapping's Invert flag to `want` (invert it iff its current state
/// differs). Mirrors C `astSetInvert`.
fn set_invert(m: &mut dyn Mapping, want: bool) {
    if m.is_inverted() != want {
        m.invert();
    }
}

/// Simplify an optional selector child Mapping and re-derive its recorded
/// invert flag so the effective application direction is preserved.
///
/// Returns `(simplified, new_recorded_inv)`. Sets `changed` to true if
/// either the simplified child differs from the original or the recorded
/// invert flag had to change.
fn simplify_child_with_invert(
    child: Option<&DynMapping>,
    recorded_inv: bool,
    changed: &mut bool,
) -> AstResult<(Option<DynMapping>, bool)> {
    match child {
        None => Ok((None, recorded_inv)),
        Some(orig) => {
            let mut simp = orig.simplify()?;
            // C reaches each encapsulated Mapping through `astSimplify`
            // (switchmap.c:1079-1090), which records the result it returns
            // whether or not it reduced anything (mapping.c:24763). `simplify`
            // records it too, except for a restricted CmpMap, which this
            // covers.
            simp.set_has_been_simplified(true);
            let effective = recorded_inv != orig.is_inverted();
            let new_inv = effective != simp.is_inverted();
            if !simp.equal(orig.as_ref()) || simp.is_inverted() != orig.is_inverted() {
                *changed = true;
            }
            Ok((Some(simp), new_inv))
        }
    }
}

/// A Mapping that encapsulates a set of alternate Mappings.
///
/// A SwitchMap is a Mapping which represents a set of alternate Mappings,
/// each of which is used to transform positions within a particular region of
/// the input or output coordinate system of the SwitchMap.
///
/// A SwitchMap can encapsulate any number of Mappings, but they must all have
/// the same number of inputs and the same number of outputs, which the
/// SwitchMap shares.
/// Each of these Mappings represents a "route" through the switch, and is
/// referred to as a route Mapping below.
/// Each route Mapping transforms positions between the input and output
/// coordinate spaces of the entire SwitchMap, but only one route Mapping is
/// used to transform any given position.
///
/// The route Mapping to use for a given position is chosen by another
/// Mapping, called the selector Mapping.
/// A SwitchMap has two selector Mappings in addition to its route Mappings:
/// the forward selector Mapping, used with the forward transformation, and
/// the inverse selector Mapping, used with the inverse transformation.
/// The forward selector Mapping must have the same number of inputs as the
/// route Mappings and one output; the inverse selector Mapping must have the
/// same number of outputs as the route Mappings and one input.
///
/// When the SwitchMap transforms a position in the forward direction, the
/// input position is first transformed by the forward transformation of the
/// forward selector Mapping, giving a selector value.
/// The nearest integer to the selector value is used to index the route
/// Mappings, the first having index 1.
/// If the index is less than 1 or greater than the number of route Mappings,
/// the output position is [`BAD_VALUE`] on every axis.
/// Otherwise the forward transformation of the selected route Mapping
/// transforms the input position to give the output position.
///
/// The inverse direction works the same way: the inverse transformation of
/// the inverse selector Mapping gives the selector value, and the inverse
/// transformation of the selected route Mapping gives the result, which is
/// [`BAD_VALUE`] on every axis for an index out of range.
///
/// Appropriate selector Mappings associate a different route Mapping with
/// each region of coordinate space; a [`SelectorMap`](super::SelectorMap) is
/// particularly suited to this.
///
/// If a compound Mapping contains a SwitchMap in series with its own inverse,
/// the two adjacent SwitchMaps are replaced by a [`UnitMap`] when the
/// compound Mapping is simplified.
pub struct SwitchMap {
    fsmap: Option<DynMapping>,
    ismap: Option<DynMapping>,
    route_maps: Vec<DynMapping>,
    fsinv: bool,
    isinv: bool,
    route_inv: Vec<bool>,
    inverted: bool,
    simplified: SimplifiedRecord,
    ident: Option<String>,
    /// The Object-class ID attribute, which a clone does not inherit.
    id: crate::object_id::ObjectId,
    /// The flags C keeps on the base Mapping class (mapping.c).
    mapping_flags: crate::mappings::MappingFlags,
    intrinsic_nin: usize,
    intrinsic_nout: usize,
}

impl SwitchMap {
    /// Create a SwitchMap from its forward selector Mapping `fsmap`, its
    /// inverse selector Mapping `ismap` and its route Mappings.
    ///
    /// `fsmap` must have a forward transformation, one output, and as many
    /// inputs as the route Mappings; `None` leaves the SwitchMap without a
    /// forward transformation.
    /// `ismap` must have an inverse transformation, one input, and as many
    /// outputs as the route Mappings; `None` leaves the SwitchMap without an
    /// inverse transformation.
    /// The route Mappings must all have the same numbers of inputs and
    /// outputs, which become those of the SwitchMap.
    /// The SwitchMap takes ownership of all the Mappings.
    ///
    /// ```
    /// use starlink_ast::mappings::{Mapping, MathMap, SwitchMap, ZoomMap};
    ///
    /// // Route 1 (negating) for negative inputs, route 2 (doubling) otherwise.
    /// let selector = MathMap::new(1, 1, &["s = qif( x < 0, 1, 2 )"], &["x"]).unwrap();
    /// let map = SwitchMap::new(
    ///     Some(Box::new(selector)),
    ///     None,
    ///     vec![
    ///         Box::new(ZoomMap::new(1, -1.0).unwrap()),
    ///         Box::new(ZoomMap::new(1, 2.0).unwrap()),
    ///     ],
    /// )
    /// .unwrap();
    /// assert_eq!(map.tran1(&[-3.0, 3.0], true).unwrap(), vec![3.0, 6.0]);
    /// assert!(!map.has_inverse());
    /// ```
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Bdpar` if `route_maps` is empty.
    /// - `ErrorCode::Intrd` if both selector Mappings are `None`, `fsmap` has
    ///   no forward transformation, or `ismap` has no inverse transformation.
    /// - `ErrorCode::Badni` if a route Mapping's number of inputs differs from
    ///   the first's, `fsmap`'s number of inputs differs from the route
    ///   Mappings', or `ismap` does not have exactly one input.
    /// - `ErrorCode::Badno` if a route Mapping's number of outputs differs
    ///   from the first's, `ismap`'s number of outputs differs from the route
    ///   Mappings', or `fsmap` does not have exactly one output.
    #[doc(alias = "astSwitchMap")]
    pub fn new(
        fsmap: Option<DynMapping>,
        ismap: Option<DynMapping>,
        route_maps: Vec<DynMapping>,
    ) -> AstResult<Self> {
        if route_maps.is_empty() {
            return Err(AstError::new(
                ErrorCode::Bdpar,
                "SwitchMap: at least one route Mapping is required",
            ));
        }
        if fsmap.is_none() && ismap.is_none() {
            return Err(AstError::new(
                ErrorCode::Intrd,
                "SwitchMap: at least one selector Mapping must be supplied",
            ));
        }

        let nin = route_maps[0].nin();
        let nout = route_maps[0].nout();

        for (i, rm) in route_maps.iter().enumerate().skip(1) {
            if rm.nin() != nin {
                return Err(AstError::new(
                    ErrorCode::Badni,
                    format!(
                        "SwitchMap: route Mapping {} has {} inputs but route 1 has {}",
                        i + 1,
                        rm.nin(),
                        nin
                    ),
                ));
            }
            if rm.nout() != nout {
                return Err(AstError::new(
                    ErrorCode::Badno,
                    format!(
                        "SwitchMap: route Mapping {} has {} outputs but route 1 has {}",
                        i + 1,
                        rm.nout(),
                        nout
                    ),
                ));
            }
        }

        if let Some(ref fs) = fsmap {
            if !fs.has_forward() {
                return Err(AstError::new(
                    ErrorCode::Intrd,
                    "SwitchMap: the forward selector Mapping is not able to transform \
                     coordinates in the forward direction",
                ));
            }
            if fs.nin() != nin {
                return Err(AstError::new(
                    ErrorCode::Badni,
                    format!(
                        "SwitchMap: forward selector has {} inputs but routes have {}",
                        fs.nin(),
                        nin
                    ),
                ));
            }
            if fs.nout() != 1 {
                return Err(AstError::new(
                    ErrorCode::Badno,
                    format!(
                        "SwitchMap: forward selector has {} outputs but should have 1",
                        fs.nout()
                    ),
                ));
            }
        }

        if let Some(ref is) = ismap {
            if !is.has_inverse() {
                return Err(AstError::new(
                    ErrorCode::Intrd,
                    "SwitchMap: the inverse selector Mapping is not able to transform \
                     coordinates in the inverse direction",
                ));
            }
            if is.nout() != nout {
                return Err(AstError::new(
                    ErrorCode::Badno,
                    format!(
                        "SwitchMap: inverse selector has {} outputs but routes have {}",
                        is.nout(),
                        nout
                    ),
                ));
            }
            if is.nin() != 1 {
                return Err(AstError::new(
                    ErrorCode::Badni,
                    format!(
                        "SwitchMap: inverse selector has {} inputs but should have 1",
                        is.nin()
                    ),
                ));
            }
        }

        let fsinv = fsmap.as_ref().map(|m| m.is_inverted()).unwrap_or(false);
        let isinv = ismap.as_ref().map(|m| m.is_inverted()).unwrap_or(false);
        let route_inv: Vec<bool> = route_maps.iter().map(|m| m.is_inverted()).collect();

        Ok(Self {
            fsmap,
            ismap,
            route_maps,
            fsinv,
            isinv,
            route_inv,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
            intrinsic_nin: nin,
            intrinsic_nout: nout,
        })
    }

    /// Construct from pre-recorded invert flags (used by deserialization).
    #[allow(dead_code)]
    pub(crate) fn from_parts(
        fsmap: Option<DynMapping>,
        ismap: Option<DynMapping>,
        route_maps: Vec<DynMapping>,
        fsinv: bool,
        isinv: bool,
        route_inv: Vec<bool>,
    ) -> AstResult<Self> {
        if route_maps.is_empty() {
            return Err(AstError::new(
                ErrorCode::Bdpar,
                "SwitchMap: at least one route Mapping is required",
            ));
        }
        let nin = route_maps[0].nin();
        let nout = route_maps[0].nout();
        Ok(Self {
            fsmap,
            ismap,
            route_maps,
            fsinv,
            isinv,
            route_inv,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
            intrinsic_nin: nin,
            intrinsic_nout: nout,
        })
    }

    /// Normalize an inverted SwitchMap into an equivalent non-inverted
    /// SwitchMap, by swapping the forward/inverse selectors and inverting
    /// each route Mapping.
    ///
    /// Returns `None` if `self` is not inverted (no normalization needed).
    /// This is the inversion-fold path of C `switchmap.c::MapMerge`
    /// (`switchmap.c:1057-1076`), reached from [`SwitchMap::map_merge`] when the
    /// SwitchMap is applied in the inverse direction.
    pub(crate) fn normalize_inverted(&self) -> AstResult<Option<Self>> {
        if !self.inverted {
            return Ok(None);
        }
        let mut new_routes: Vec<DynMapping> = Vec::with_capacity(self.route_maps.len());
        for rm in &self.route_maps {
            let mut r = rm.clone();
            r.invert();
            new_routes.push(r);
        }
        let new_fsmap = self.ismap.clone().map(|mut m| {
            m.invert();
            m
        });
        let new_ismap = self.fsmap.clone().map(|mut m| {
            m.invert();
            m
        });
        let normalized = SwitchMap::new(new_fsmap, new_ismap, new_routes)?;
        Ok(Some(normalized))
    }

    /// The forward selector Mapping, if the SwitchMap has one.
    pub fn forward_selector(&self) -> Option<&dyn Mapping> {
        self.fsmap.as_deref()
    }

    /// The inverse selector Mapping, if the SwitchMap has one.
    pub fn inverse_selector(&self) -> Option<&dyn Mapping> {
        self.ismap.as_deref()
    }

    /// The route Mappings.
    pub fn route_maps(&self) -> &[DynMapping] {
        &self.route_maps
    }

    /// The number of route Mappings.
    pub fn nroute(&self) -> usize {
        self.route_maps.len()
    }

    /// Recorded forward selector invert flag.
    #[allow(dead_code)]
    pub(crate) fn fsinv(&self) -> bool {
        self.fsinv
    }

    /// Recorded inverse selector invert flag.
    #[allow(dead_code)]
    pub(crate) fn isinv(&self) -> bool {
        self.isinv
    }

    /// Recorded route invert flags.
    #[allow(dead_code)]
    pub(crate) fn route_inv(&self) -> &[bool] {
        &self.route_inv
    }

    /// Return the selector Mapping to use for the given transform direction,
    /// as a clone whose Invert flag is already set so that calling
    /// `.transform(pts, forward)` (with the *plain* `forward` flag) applies
    /// the correct selector. Faithful port of C `switchmap.c::GetSelector`
    /// (521): pick ismap/fsmap by `(swinv XOR fwd)`, restore its recorded
    /// invert flag, then invert again if the SwitchMap itself is inverted.
    fn resolve_selector(&self, forward: bool) -> Option<DynMapping> {
        let swinv = self.inverted;
        let (base, recorded_inv) = if (!swinv && !forward) || (swinv && forward) {
            (self.ismap.as_ref()?, self.isinv)
        } else {
            (self.fsmap.as_ref()?, self.fsinv)
        };
        let mut m = base.clone();
        set_invert(m.as_mut(), recorded_inv);
        if swinv {
            m.invert();
        }
        Some(m)
    }

    /// Return the route Mapping for `route_idx` as a clone whose Invert flag
    /// is set so that `.transform(pts, forward)` applies the correct
    /// direction. Faithful port of C `switchmap.c::GetRoute` (429): restore
    /// the recorded invert flag, then invert again if the SwitchMap is
    /// inverted.
    fn resolve_route(&self, route_idx: usize) -> DynMapping {
        let mut m = self.route_maps[route_idx].clone();
        set_invert(m.as_mut(), self.route_inv[route_idx]);
        if self.inverted {
            m.invert();
        }
        m
    }

    /// Simplify each encapsulated Mapping and rebuild the SwitchMap around the
    /// results (`switchmap.c:1077-1100`). The returned flag is C's `simp`: it
    /// reports whether any child's simplification returned a different Mapping,
    /// and is false alongside a clone of `self` when none did.
    ///
    /// The flag is what decides a rebuild, rather than a comparison of the two
    /// SwitchMaps, because C compares child pointers (`sfsmap != map->fsmap`)
    /// and a rebuilt SwitchMap can be behaviorally equal to the original: an
    /// inverted child replaced by its forward equal transforms identically.
    ///
    /// When a child's simplification changes its `is_inverted()` flag (e.g.
    /// `ZoomMap(2, inverted)` → `ZoomMap(0.5, forward)`), the recorded
    /// `fsinv` / `isinv` / `route_inv` is re-derived so that the effective
    /// application direction (`recorded_inv != is_inverted`) is preserved.
    /// Otherwise the SwitchMap would silently flip the child's direction.
    fn reduced_children(&self) -> AstResult<(SwitchMap, bool)> {
        let mut changed = false;

        let (simp_fs, new_fsinv) =
            simplify_child_with_invert(self.fsmap.as_ref(), self.fsinv, &mut changed)?;

        let (simp_is, new_isinv) =
            simplify_child_with_invert(self.ismap.as_ref(), self.isinv, &mut changed)?;

        let mut simp_routes: Vec<DynMapping> = Vec::with_capacity(self.route_maps.len());
        let mut simp_route_inv: Vec<bool> = Vec::with_capacity(self.route_maps.len());
        for (rm, &recorded_inv) in self.route_maps.iter().zip(self.route_inv.iter()) {
            let mut s = rm.simplify()?;
            s.set_has_been_simplified(true);
            let effective_inv = recorded_inv != rm.is_inverted();
            let new_inv = effective_inv != s.is_inverted();
            if !s.equal(rm.as_ref()) || s.is_inverted() != rm.is_inverted() {
                changed = true;
            }
            simp_routes.push(s);
            simp_route_inv.push(new_inv);
        }

        if !changed {
            return Ok((self.clone(), false));
        }

        let new_fs = simp_fs.or_else(|| self.fsmap.clone());
        let new_is = simp_is.or_else(|| self.ismap.clone());
        let mut new_sw = SwitchMap::from_parts(
            new_fs,
            new_is,
            simp_routes,
            new_fsinv,
            new_isinv,
            simp_route_inv,
        )?;
        if self.inverted {
            new_sw.invert();
        }
        Ok((new_sw, true))
    }
}

impl fmt::Debug for SwitchMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SwitchMap")
            .field("nin", &self.nin())
            .field("nout", &self.nout())
            .field("nroute", &self.route_maps.len())
            .field("inverted", &self.inverted)
            .finish()
    }
}

impl Clone for SwitchMap {
    fn clone(&self) -> Self {
        SwitchMap {
            fsmap: self.fsmap.clone(),
            ismap: self.ismap.clone(),
            route_maps: self.route_maps.clone(),
            fsinv: self.fsinv,
            isinv: self.isinv,
            route_inv: self.route_inv.clone(),
            inverted: self.inverted,
            simplified: self.simplified,
            ident: self.ident.clone(),
            id: Default::default(),
            mapping_flags: self.mapping_flags.clone(),
            intrinsic_nin: self.intrinsic_nin,
            intrinsic_nout: self.intrinsic_nout,
        }
    }
}

/// The number of the route a selector value picks, counted from 1, or 0 for
/// none: C takes `(int)round(sel)` and ignores one outside the routes. Testing
/// the rounded value against `1..=nroute` before converting it gives the same
/// answer for every value, including those beyond any integer, and rejects a
/// bad value and a NaN as it does any other.
fn route_number(sel: f64, nroute: usize) -> usize {
    let r = sel.round();
    if (r >= 1.0) & (r <= nroute as f64) {
        r as usize
    } else {
        0
    }
}

impl SwitchMap {
    /// The transformation, under the bad-value rule `R`: [`Checked`] for
    /// [`Mapping::transform_into`], [`Propagate`] for
    /// [`Mapping::transform_into_nan`].
    fn transform_under<R: BadRule>(
        &self,
        pts: Points<'_>,
        forward: bool,
        mut out: PointsMut<'_>,
    ) -> AstResult<()> {
        crate::mappings::validate_transform_into(self, &pts, forward, Some(&out))?;
        let effective_fwd = forward != self.inverted;
        let npoint = pts.npoint();
        let nroute = self.route_maps.len();
        let ncin = pts.ncoord();
        let ncout = if forward { self.nout() } else { self.nin() };

        // Resolve the selector into a clone whose Invert flag is already set
        // so it is applied with the plain `forward` flag (C GetSelector +
        // astTransform(selmap, in, forward, ...)).
        let sel = self.resolve_selector(forward).ok_or_else(|| {
            AstError::new(
                ErrorCode::Intrd,
                format!(
                    "SwitchMap: no {} selector Mapping available",
                    if effective_fwd { "forward" } else { "inverse" }
                ),
            )
        })?;

        let nsel = if forward { sel.nout() } else { sel.nin() };
        let mut sel_out = PointSet::zeros(npoint, nsel);
        R::transform(sel.as_ref(), pts.clone(), forward, sel_out.as_points_mut())?;

        // The points of each route, after those with none: a list for those
        // too means that no branch depends on the route.
        let mut route_points: Vec<Vec<usize>> = vec![Vec::new(); nroute + 1];
        for (ipoint, &sv) in sel_out.axis(0).iter().enumerate() {
            route_points[route_number(sv, nroute)].push(ipoint);
        }
        if !route_points[0].is_empty() {
            for axis in out.axes_iter_mut().take(ncout) {
                axis[..npoint].fill(R::BAD);
            }
        }

        for (iroute, points) in route_points[1..].iter().enumerate() {
            if points.is_empty() {
                continue;
            }
            let route = self.resolve_route(iroute);
            let mut batch_in = PointSet::zeros(points.len(), ncin);
            for j in 0..ncin {
                let axis = pts.axis(j);
                for (v, &ipoint) in batch_in.axis_mut(j).iter_mut().zip(points) {
                    *v = axis[ipoint];
                }
            }
            let mut batch_out = PointSet::zeros(points.len(), ncout);
            R::transform(
                route.as_ref(),
                batch_in.as_points(),
                forward,
                batch_out.as_points_mut(),
            )?;
            for j in 0..ncout {
                let axis = out.axis_mut(j);
                for (&v, &ipoint) in batch_out.axis(j).iter().zip(points) {
                    axis[ipoint] = v;
                }
            }
        }
        Ok(())
    }
}

impl Mapping for SwitchMap {
    fn mapping_flags(&self) -> &crate::mappings::MappingFlags {
        &self.mapping_flags
    }

    fn mapping_flags_mut(&mut self) -> &mut crate::mappings::MappingFlags {
        &mut self.mapping_flags
    }

    /// switchmap.c `RemoveRegions`: remove the Regions from every route
    /// Mapping and both selectors.
    fn mapping_without_regions(&self) -> Option<DynMapping> {
        // Each changed component that is a Frame becomes a UnitMap
        // (switchmap.c `RemoveRegions`).
        let without = |m: &DynMapping| m.mapping_without_regions().map(super::frame_as_unit_map);
        let fs = self.fsmap.as_ref().and_then(without);
        let is = self.ismap.as_ref().and_then(without);
        let routes: Vec<Option<DynMapping>> = self.route_maps.iter().map(without).collect();
        if fs.is_none() && is.is_none() && routes.iter().all(Option::is_none) {
            return None;
        }
        let mut new = self.clone();
        if let Some(fs) = fs {
            new.fsmap = Some(fs);
        }
        if let Some(is) = is {
            new.ismap = Some(is);
        }
        for (slot, route) in new.route_maps.iter_mut().zip(routes) {
            if let Some(route) = route {
                *slot = route;
            }
        }
        Some(Box::new(new))
    }

    fn nin(&self) -> usize {
        if self.inverted {
            self.intrinsic_nout
        } else {
            self.intrinsic_nin
        }
    }

    fn nout(&self) -> usize {
        if self.inverted {
            self.intrinsic_nin
        } else {
            self.intrinsic_nout
        }
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }

    fn invert_orientation(&mut self) {
        self.inverted = !self.inverted;
    }

    // The selectors define the original directions; Invert swaps them, as the
    // base class's TranForward and TranInverse do (mapping.c).
    fn has_forward(&self) -> bool {
        if self.inverted {
            self.ismap.is_some()
        } else {
            self.fsmap.is_some()
        }
    }

    fn has_inverse(&self) -> bool {
        if self.inverted {
            self.fsmap.is_some()
        } else {
            self.ismap.is_some()
        }
    }

    fn dump_tran_flags(&self) -> (bool, bool) {
        // C passes the computed selector availability to astInitMapping
        // (switchmap.c).
        (self.fsmap.is_some(), self.ismap.is_some())
    }

    fn ident(&self) -> &str {
        self.ident.as_deref().unwrap_or("")
    }

    fn set_ident(&mut self, ident: &str) {
        self.ident = Some(ident.to_string());
    }

    fn clear_ident(&mut self) {
        self.ident = None;
    }

    fn test_ident(&self) -> bool {
        self.ident.is_some()
    }

    fn id(&self) -> &str {
        self.id.get()
    }
    fn set_id(&mut self, id: &str) {
        self.id.set(id);
    }
    fn clear_id(&mut self) {
        self.id.clear();
    }
    fn test_id(&self) -> bool {
        self.id.test()
    }

    fn has_been_simplified(&self) -> bool {
        self.simplified.get(self.inverted)
    }

    fn set_has_been_simplified(&mut self, flag: bool) {
        self.simplified.set(self.inverted, flag);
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

    fn rate(&self, at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, at, ax1, ax2)?;
        // switchmap.c Rate: with no forward selector the rate is bad.
        let Some(sel) = self.resolve_selector(true) else {
            return Ok(BAD_VALUE);
        };

        let pts = PointSet::from_rows([at]);
        let sel_out = sel.transform(&pts, true)?;
        let sv = sel_out.axis(0)[0];

        let Some(idx) = route_number(sv, self.route_maps.len()).checked_sub(1) else {
            return Ok(BAD_VALUE);
        };

        // The resolved route is oriented as this SwitchMap applies it, and
        // C asks that route's own Rate whatever its orientation.
        self.resolve_route(idx).rate(at, ax1, ax2)
    }

    fn equal(&self, other: &dyn Mapping) -> bool {
        let Some(other_sw) = other.as_any().downcast_ref::<SwitchMap>() else {
            return false;
        };
        if self.route_maps.len() != other_sw.route_maps.len() {
            return false;
        }

        // Compare the two SwitchMaps *semantically*, resolving each one's own
        // Invert flag into its selectors and routes (C `switchmap.c::Equal`
        // via GetSelector/GetRoute, 229). This makes an inverted SwitchMap
        // compare equal to the equivalent non-inverted normal form.
        let sel_eq = |a: Option<DynMapping>, b: Option<DynMapping>| match (a, b) {
            (Some(a), Some(b)) => a.equal(b.as_ref()),
            (None, None) => true,
            _ => false,
        };

        // Forward selector.
        if !sel_eq(self.resolve_selector(true), other_sw.resolve_selector(true)) {
            return false;
        }
        // Inverse selector.
        if !sel_eq(
            self.resolve_selector(false),
            other_sw.resolve_selector(false),
        ) {
            return false;
        }
        // Route Mappings (resolved for a forward application).
        for i in 0..self.route_maps.len() {
            let a = self.resolve_route(i);
            let b = other_sw.resolve_route(i);
            if !a.equal(b.as_ref()) {
                return false;
            }
        }
        true
    }

    fn map_merge(
        &self,
        ctx: &mut super::simplify::MergeCtx,
        where_: usize,
        series: bool,
    ) -> Option<usize> {
        // C cancels the SwitchMap against a neighbor first
        // (switchmap.c:992-1051) and attempts the self-reduction only when that
        // made no change (:1052-1056). The order matters: an effectively
        // inverted SwitchMap normalized first would no longer carry the opposite
        // invert flag its partner cancels against.
        if series && let Some(modified) = merge_with_neighbour(ctx, where_) {
            return Some(modified);
        }

        // The self-reduction is an either/or keyed on the *list's* invert flag
        // rather than the SwitchMap's own (:1057-1100): an effectively inverted
        // SwitchMap is replaced by the equal forward form, applied forward, and
        // nothing else happens on this pass; only a forward one has its
        // encapsulated Mappings simplified. Reporting the change brings the
        // nominate loop back to do the children over the new object. Tracing C
        // on switchmap_invert_normalize shows exactly that: the same SwitchMap
        // nominated at `inv=1`, then again at `inv=0`, then a third time once
        // the children had been reduced.
        if ctx.entry(where_).1 != self.is_inverted() {
            let mut inverted = self.clone();
            if !inverted.is_inverted() {
                inverted.invert();
            }
            let normalized = ctx.settle(inverted.normalize_inverted())?;
            ctx.set_pair_single(where_, (Box::new(normalized), false, false));
            return Some(where_);
        }

        // An error simplifying a child is passed up, as C leaves it in the
        // global status.
        let (reduced, changed) = ctx.settle(self.reduced_children().map(Some))?;
        if changed {
            let (eff, orig) = {
                let e = ctx.entry(where_);
                (e.1, e.2)
            };
            ctx.set_pair_single(where_, (Box::new(reduced), eff, orig));
            return Some(where_);
        }
        None
    }

    fn clone_box(&self) -> DynMapping {
        Box::new(self.clone())
    }
}

impl crate::serial::Serializable for SwitchMap {
    fn class_name(&self) -> &'static str {
        "SwitchMap"
    }

    fn to_node(&self) -> AstResult<crate::serial::Node> {
        use crate::serial::{MappingToNode, Node, write_mapping_base};

        let mut node = Node::new(self.class_name());
        node.class_comment = Some("Alternate regionalised Mapping".to_string());
        write_mapping_base(&mut node, self)?;

        if let Some(fs) = self.forward_selector() {
            let fs_node = MappingToNode::to_node(fs)?;
            node.push_object(
                "FSMap",
                fs_node,
                Some("Forward selector Mapping".to_string()),
            );
            node.write_int(
                "FSInv",
                self.fsinv,
                false,
                i64::from(self.fsinv),
                if self.fsinv {
                    "Fwd selector used in inverse direction"
                } else {
                    "Fwd selector used in forward direction"
                },
            );
        }

        if let Some(is) = self.inverse_selector() {
            let is_node = MappingToNode::to_node(is)?;
            node.push_object(
                "ISMap",
                is_node,
                Some("Inverse selector Mapping".to_string()),
            );
            node.write_int(
                "ISInv",
                self.isinv,
                false,
                i64::from(self.isinv),
                if self.isinv {
                    "Inv selector used in inverse direction"
                } else {
                    "Inv selector used in forward direction"
                },
            );
        }

        for (i, rm) in self.route_maps.iter().enumerate() {
            let key = format!("RMap{}", i + 1);
            let rm_node = MappingToNode::to_node(rm.as_ref())?;
            node.push_object(&key, rm_node, Some("Route Mapping".to_string()));

            let inv = self.route_inv[i];
            node.write_int(
                &format!("RInv{}", i + 1),
                inv,
                false,
                i64::from(inv),
                if inv {
                    "Route Mapping used in inverse direction"
                } else {
                    "Route Mapping used in forward direction"
                },
            );
        }

        Ok(node)
    }

    fn from_node(node: &crate::serial::Node) -> AstResult<Self> {
        use crate::serial::read_mapping_base;

        // Each class's items come from its own part of the description, as
        // C's loaders read them through astReadClassData (channel.c).
        let whole = node;
        let node = &whole.section("SwitchMap");
        let base = read_mapping_base(whole);

        // The selector and route Mappings, checked as switchmap.c
        // `astLoadSwitchMap` checks them: the routes, read in turn until the
        // first that is missing, must all have the inputs and outputs of the
        // first, which are the SwitchMap's; a forward selector takes those
        // inputs to one output, an inverse selector one input to those
        // outputs; and there must be at least one of each kind.
        let class = &whole.class;
        let fsinv = node.get_int("FSInv", 0) != 0;
        let isinv = node.get_int("ISInv", 0) != 0;
        let selector = |key: &str, inv: bool, item: &str| match node.get_object(key) {
            Some(n) => crate::serial::check_loaded_map(Some(n), inv, class, item).map(Some),
            None => Ok(None),
        };
        let fs = selector("FSMap", fsinv, "forward selector Mapping")?;
        let is = selector("ISMap", isinv, "inverse selector Mapping")?;

        let mut route_maps: Vec<DynMapping> = Vec::new();
        let mut route_inv: Vec<bool> = Vec::new();
        let (mut nin, mut nout) = (0, 0);
        while let Some(rm_node) = node.get_object(&format!("RMap{}", route_maps.len() + 1)) {
            let i = route_maps.len() + 1;
            let inv = node.get_int(&format!("RInv{i}"), 0) != 0;
            let (map, cnin, cnout) =
                crate::serial::check_loaded_map(Some(rm_node), inv, class, "route Mapping")?;
            if i == 1 {
                (nin, nout) = (cnin, cnout);
            } else if (cnin, cnout) != (nin, nout) {
                return Err(AstError::new(
                    ErrorCode::Lderr,
                    format!(
                        "astLoad({class}): Route Mapping number {i} read for a {class} has \
                         {cnin} input(s) and {cnout} output(s) but the first route Mapping has \
                         {nin} and {nout}."
                    ),
                ));
            }
            route_maps.push(map);
            route_inv.push(inv);
        }
        if route_maps.is_empty() {
            return Err(AstError::new(
                ErrorCode::Lderr,
                format!("astLoad({class}): No route Mappings were read for a {class}."),
            ));
        }
        if let Some((_, cnin, cnout)) = &fs
            && (*cnin != nin || *cnout != 1)
        {
            return Err(AstError::new(
                ErrorCode::Lderr,
                format!(
                    "astLoad({class}): The forward selector Mapping read for a {class} has \
                     {cnin} input(s) and {cnout} output(s) but should have {nin} and 1."
                ),
            ));
        }
        if let Some((_, cnin, cnout)) = &is
            && (*cnin != 1 || *cnout != nout)
        {
            return Err(AstError::new(
                ErrorCode::Lderr,
                format!(
                    "astLoad({class}): The inverse selector Mapping read for a {class} has \
                     {cnin} input(s) and {cnout} output(s) but should have 1 and {nout}."
                ),
            ));
        }
        if fs.is_none() && is.is_none() {
            return Err(AstError::new(
                ErrorCode::Lderr,
                format!("astLoad({class}): No selector Mappings were read for a {class}."),
            ));
        }
        crate::serial::check_loaded_coords(class, &base, nin, nout)?;
        let fsmap = fs.map(|(m, _, _)| m);
        let ismap = is.map(|(m, _, _)| m);

        let mut sw = SwitchMap::from_parts(fsmap, ismap, route_maps, fsinv, isinv, route_inv)?;
        if base.inverted {
            sw.invert();
        }

        sw.set_has_been_simplified(base.has_been_simplified);
        Ok(sw)
    }
}

/// The neighbor half of C's SwitchMap `MapMerge` (switchmap.c:992-1051): the
/// SwitchMap above the nominated one, or failing that the one below, is
/// inverted and compared with the nominated SwitchMap by `astEqual`; if they
/// are equal the pair is replaced by a UnitMap.
///
/// `astEqual` sees the two objects as they are, with their own Invert
/// attributes, which C leaves untouched until the list is rebuilt
/// (cmpmap.c:3881); in a [`MergeCtx`](super::simplify::MergeCtx) entry that is
/// the stored orientation, not the direction the list applies it in.
fn merge_with_neighbour(ctx: &mut super::simplify::MergeCtx, where_: usize) -> Option<usize> {
    let is_switch = |i: usize| ctx.entry(i).0.as_ref().as_any().is::<SwitchMap>();
    let (neb, ilo) = if where_ + 1 < ctx.len() && is_switch(where_ + 1) {
        (where_ + 1, where_)
    } else if where_ > 0 && is_switch(where_ - 1) {
        (where_ - 1, where_ - 1)
    } else {
        return None;
    };
    let as_object = |i: usize| {
        let (map, _, orig) = ctx.entry(i);
        let mut map = map.clone();
        if *orig {
            map.invert();
        }
        map
    };
    let this = as_object(where_);
    let mut swneb = as_object(neb);
    swneb.invert();
    if !this.equal(swneb.as_ref()) {
        return None;
    }
    let nin = as_object(ilo).nin();
    ctx.replace_range_with(ilo, ilo + 1, Box::new(UnitMap::within_limit(nin)));
    Some(where_)
}
