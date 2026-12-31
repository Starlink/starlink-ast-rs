// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Mapping which represents differentiation (a single Jacobian element).
//!
//! See [`RateMap`].

use std::fmt;

use crate::coords::{Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::helpers::{BadRule, Checked, Propagate};
use crate::serial::{MappingToNode, Node, Serializable, read_mapping_base, write_mapping_base};

use super::unit::UnitMap;
use super::{DynMapping, Mapping};
use crate::mappings::SimplifiedRecord;

/// Mapping which represents differentiation.
///
/// A RateMap is a Mapping which represents a single element of the Jacobian
/// matrix of another Mapping.
/// The Mapping for which the Jacobian is required is specified when the new
/// RateMap is created, and is referred to as the "encapsulated Mapping"
/// below.
///
/// The number of inputs to a RateMap is the same as the number of inputs to
/// its encapsulated Mapping.
/// The number of outputs from a RateMap is always one.
/// This one output equals the rate of change of a specified output of the
/// encapsulated Mapping with respect to a specified input of the encapsulated
/// Mapping ([`ax1`](RateMap::ax1) and [`ax2`](RateMap::ax2)).
///
/// A RateMap which has not been inverted does not define an inverse
/// transformation.
/// If a RateMap has been inverted then it defines an inverse transformation
/// but not a forward transformation.
///
/// ```
/// use starlink_ast::mappings::{Mapping, MathMap, RateMap};
///
/// let square = MathMap::new(1, 1, &["y = x * x"], &["x = sqrt(y)"]).unwrap();
/// let rate = RateMap::new(Box::new(square), 1, 1).unwrap();
/// assert!(!rate.has_inverse());
/// let d = rate.tran1(&[3.0], true).unwrap();
/// assert!((d[0] - 6.0).abs() < 1e-6);
/// ```
pub struct RateMap {
    /// The encapsulated mapping whose derivative is computed.
    map: DynMapping,
    /// 1-based index of the output axis being differentiated.
    ax1: usize,
    /// 1-based index of the input axis being varied.
    ax2: usize,
    /// Whether this RateMap is inverted.
    inverted: bool,
    /// Whether simplification is inhibited.
    simplified: SimplifiedRecord,
    ident: Option<String>,
    /// The Object-class ID attribute, which a clone does not inherit.
    id: crate::object_id::ObjectId,
    /// The flags C keeps on the base Mapping class (mapping.c).
    mapping_flags: crate::mappings::MappingFlags,
    /// The encapsulated Mapping's Invert flag as it stood when this RateMap was
    /// built — C's `RateMap.invert` (`ratemap.h:152`), written as the `Inv`
    /// card.
    ///
    /// Distinct from the child's own current flag, and load-bearing in both
    /// directions: `MapMerge` reduces the child at *this* orientation
    /// (`ratemap.c:710-715`), and the dump reports it.
    invert_snapshot: bool,
}

impl RateMap {
    /// Create a RateMap for the rate of change of output `ax1` of `map` with
    /// respect to its input `ax2`.
    ///
    /// `ax1` is the 1-based index of the output of the encapsulated Mapping
    /// whose rate of change is required: the numerator of the Jacobian
    /// element.
    /// `ax2` is the 1-based index of the input of the encapsulated Mapping
    /// which is varied: the denominator.
    /// The RateMap takes ownership of `map`.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Intrd` if `map` has no forward transformation.
    /// - `ErrorCode::Innco` if `ax1` is not an output of `map` or `ax2` is not
    ///   one of its inputs.
    #[doc(alias = "astRateMap")]
    pub fn new(map: DynMapping, ax1: usize, ax2: usize) -> AstResult<Self> {
        // The encapsulated mapping must have a forward transformation.
        if !map.has_forward() {
            return Err(AstError::new(
                ErrorCode::Intrd,
                "RateMap: the encapsulated Mapping has no forward transformation",
            ));
        }

        // Validate axis indices (1-based).
        let nout = map.nout();
        let nin = map.nin();
        if ax1 < 1 || ax1 > nout {
            return Err(AstError::new(
                ErrorCode::Innco,
                format!("RateMap: output axis {ax1} is out of range (1..{nout})"),
            ));
        }
        if ax2 < 1 || ax2 > nin {
            return Err(AstError::new(
                ErrorCode::Innco,
                format!("RateMap: input axis {ax2} is out of range (1..{nin})"),
            ));
        }

        let invert_snapshot = map.is_inverted();

        Ok(Self {
            map,
            ax1,
            ax2,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
            invert_snapshot,
        })
    }

    /// The encapsulated mapping.
    #[allow(dead_code)]
    pub(crate) fn map(&self) -> &dyn Mapping {
        self.map.as_ref()
    }

    /// Invert the encapsulated Mapping, as it is stored, leaving the rate this
    /// RateMap gives as it was: that is the rate in the direction the Mapping
    /// had when the RateMap was made.
    // What `astInvert` does in C on a Mapping that a RateMap also points to.
    pub(crate) fn invert_stored_map(&mut self) {
        self.map.invert();
    }

    /// The 1-based index of the output of the encapsulated Mapping whose rate
    /// of change this RateMap gives.
    #[allow(dead_code)]
    pub fn ax1(&self) -> usize {
        self.ax1
    }

    /// The 1-based index of the input of the encapsulated Mapping that is
    /// varied.
    #[allow(dead_code)]
    pub fn ax2(&self) -> usize {
        self.ax2
    }

    /// Intrinsic nin (before considering self.inverted).
    fn intrinsic_nin(&self) -> usize {
        self.map.nin()
    }

    /// Intrinsic nout (before considering self.inverted) — always 1.
    fn intrinsic_nout(&self) -> usize {
        1
    }

    /// C's replace-with-simpler step: simplify the encapsulated Mapping and
    /// rebuild the RateMap around the result (`ratemap.c:710-745`). `None` when
    /// the child does not reduce, which is C's "no simplification took place".
    ///
    /// C sets the encapsulated Mapping's Invert to `map->invert` — the value it
    /// held when the RateMap was built, which the `Inv` card carries — before
    /// simplifying it, and restores the stored value afterwards
    /// (`ratemap.c:710-715`, `:806-808`). So the reduction runs at the
    /// construction-time orientation, not at whatever the child happens to
    /// store now. Tracing C on `cap_cmpmap_01` shows this directly: the
    /// encapsulated CmpMap dumps `Invert = 1` and C enters `astSimplify` on it
    /// with `inv=0`.
    fn reduced_child(&self) -> AstResult<Option<DynMapping>> {
        let mut oriented = self.map.clone_box();
        if oriented.is_inverted() != self.invert_snapshot {
            oriented.invert();
        }
        let mut simp_map = oriented.simplify()?;
        // Restore the stored orientation, as C's closing `astSetInvert` does.
        if simp_map.is_inverted() != self.map.is_inverted() {
            simp_map.invert();
        }
        simp_map.set_has_been_simplified(true);

        let changed =
            simp_map.is_inverted() != self.map.is_inverted() || !simp_map.equal(self.map.as_ref());
        if !changed {
            return Ok(None);
        }

        let mut new_rm = RateMap::new(simp_map, self.ax1, self.ax2)?;
        if self.inverted {
            new_rm.invert();
        }
        Ok(Some(Box::new(new_rm)))
    }
}

// Manual Debug impl because DynMapping (Box<dyn Mapping>) is not Debug.
impl fmt::Debug for RateMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RateMap")
            .field("nin", &self.nin())
            .field("nout", &self.nout())
            .field("ax1", &self.ax1)
            .field("ax2", &self.ax2)
            .field("inverted", &self.inverted)
            .finish()
    }
}

impl Clone for RateMap {
    fn clone(&self) -> Self {
        RateMap {
            map: self.map.clone(),
            ax1: self.ax1,
            ax2: self.ax2,
            inverted: self.inverted,
            simplified: self.simplified,
            ident: self.ident.clone(),
            id: Default::default(),
            mapping_flags: self.mapping_flags.clone(),
            invert_snapshot: self.invert_snapshot,
        }
    }
}

impl RateMap {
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
        let npoint = pts.npoint();
        // A RateMap defines no inverse (no forward when inverted), and
        // validate_transform_into has refused that direction.
        debug_assert!(forward != self.inverted);

        // ratemap.c Transform asks the encapsulated Mapping's Rate at every
        // point, bad inputs included, since an analytic Rate may not depend
        // on the axis that is bad. The Mapping is first set back to the
        // orientation it had when the RateMap was made.
        let reoriented;
        let emap: &dyn Mapping = if self.map.is_inverted() != self.invert_snapshot {
            let mut m = self.map.clone_box();
            m.invert();
            reoriented = m;
            reoriented.as_ref()
        } else {
            self.map.as_ref()
        };
        let mut at = vec![0.0; pts.ncoord()];
        let rates = &mut out.axis_mut(0)[..npoint];
        for (i, rate) in rates.iter_mut().enumerate() {
            for (v, axis) in at.iter_mut().zip(pts.axis_slices()) {
                *v = axis[i];
            }
            *rate = R::stored(emap.rate(&at, self.ax1, self.ax2)?);
        }
        Ok(())
    }
}

impl Mapping for RateMap {
    fn mapping_flags(&self) -> &crate::mappings::MappingFlags {
        &self.mapping_flags
    }

    fn mapping_flags_mut(&mut self) -> &mut crate::mappings::MappingFlags {
        &mut self.mapping_flags
    }

    /// ratemap.c `RemoveRegions`: remove the Regions from the Mapping whose
    /// rate is found.
    fn mapping_without_regions(&self) -> Option<DynMapping> {
        // A changed component that is a Frame becomes a UnitMap with the
        // RateMap's inputs (ratemap.c `RemoveRegions`).
        let map = match self.map.mapping_without_regions()? {
            map if super::is_a_frame(map.as_ref()) => {
                Box::new(UnitMap::within_limit(self.nin())) as DynMapping
            }
            map => map,
        };
        let mut new = self.clone();
        new.map = map;
        Some(Box::new(new))
    }

    fn nin(&self) -> usize {
        if self.inverted {
            self.intrinsic_nout()
        } else {
            self.intrinsic_nin()
        }
    }

    fn nout(&self) -> usize {
        if self.inverted {
            self.intrinsic_nin()
        } else {
            self.intrinsic_nout()
        }
    }

    fn is_inverted(&self) -> bool {
        self.inverted
    }

    fn invert_orientation(&mut self) {
        self.inverted = !self.inverted;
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

    fn map_merge(
        &self,
        ctx: &mut super::simplify::MergeCtx,
        where_: usize,
        series: bool,
    ) -> Option<usize> {
        // C opens its MapMerge by simplifying the encapsulated Mapping and
        // rebuilding the RateMap around the result (ratemap.c:717-727), then
        // falls through to cancelling against an inverse neighbor in series.
        super::simplify::self_reduce_map_merge(self, self.reduced_child(), ctx, where_, series)
    }

    fn try_merge(
        &self,
        other: &dyn Mapping,
        series: bool,
        self_inv: bool,
        other_inv: bool,
    ) -> Option<DynMapping> {
        // RateMap merging only works in series.
        if !series {
            return None;
        }

        // The other mapping must also be a RateMap.
        let other_rm = other.as_any().downcast_ref::<RateMap>()?;

        // Can only cancel if the invert flags are opposite.
        if self_inv == other_inv {
            return None;
        }

        // Check that the axis indices match.
        if self.ax1 != other_rm.ax1 || self.ax2 != other_rm.ax2 {
            return None;
        }

        // Check that the encapsulated mappings are equal.
        // We need to compare them with their construction-time invert states.
        if !self.map.equal(other_rm.map.as_ref()) {
            return None;
        }

        // RateMap cancels with its inverse → UnitMap.
        // In the C code, both entries in the map_list are replaced by
        // UnitMap(nax). For try_merge which returns a single merged mapping,
        // we return a UnitMap with the appropriate number of axes.
        //
        // When self_inv=false: self has nin=N, nout=1; other(inv) has nin=1, nout=N
        //   In series: self.nout=1 must equal other.nin=1 ✓
        //   Result: nin=N (from self.nin), nout=N (from other.nout)
        //   But that's not a UnitMap(N) since the dims don't match...
        //   Actually the C code replaces BOTH mappings with UnitMap(nax),
        //   effectively removing the pair. In our try_merge interface, the
        //   returned mapping replaces both. For series: input goes through
        //   self(N→1) then other(1→N). The pair should cancel to UnitMap(N).
        //   But dims don't actually match for series composition (N→1→N ≠ N→N).
        //   The C code works differently — it replaces each mapping individually
        //   in the list with a UnitMap. So each gets UnitMap(nax) where nax
        //   preserves the flow.
        //
        // For our interface (single merged result replacing both), the dims
        // must be consistent: merged.nin = self_effective.nin, merged.nout = other_effective.nout.
        // self_inv=false: self_eff.nin=N, other_eff(inv).nout=N → merged is UnitMap(N)? No,
        //   self_eff.nout=1, other_eff.nin=1, so series is valid (1==1).
        //   merged.nin=N, merged.nout=N → but RateMap(N→1) then inv_RateMap(1→N) is N→N.
        //   However this isn't a UnitMap in general, it's only valid because they cancel.
        // The C code's approach is to replace each with UnitMap individually, which
        // means self becomes UnitMap(N→N? no... UnitMap(1→1) for the nout=1 case.
        //
        // Looking at the C code again: line 793-800:
        //   nax is set to astGetNout(rmap1) or astGetNin(rmap1) depending on direction.
        //   Both map_list entries are replaced with UnitMap(nax).
        // When self_inv=false (forward RateMap at position `where`):
        //   For lower neighbor (cancel=where-1): nax = astGetNout(rmap1) = 1
        //   For upper neighbor (cancel=where+1): nax = astGetNin(rmap1) = N
        // This means: the C code replaces both with UnitMap(nax) which are then
        // simplified out by the CmpMap simplifier.
        //
        // For our try_merge: the merged result must have
        //   nin = effective_nin(self) and nout = effective_nout(other)
        // self_inv=false: eff_nin(self) = N; other_inv=true: eff_nout(other) = N
        // → UnitMap(N)? No, that doesn't work because the middle dimension is 1.
        //
        // Actually, in the simplify engine, try_merge returns a SINGLE mapping that
        // replaces both. The engine expects merged.nin = self_eff.nin and
        // merged.nout = other_eff.nout. For:
        //   self_inv=false: self_eff is RateMap(N→1)
        //   other_inv=true: other_eff is inv(RateMap) = RateMap(1→N)
        //   series: (N→1) then (1→N), but they cancel so result is N→N = UnitMap(N)
        //   Wait, but (N→1→N) doesn't cancel to identity in general.
        //   It only works because RateMap+inv(RateMap) is defined as cancelling.
        //
        // Actually wait — the simplify engine checks dimensions before calling try_merge.
        // For series, it requires self.nout == other.nin (accounting for inversion).
        // self_inv=false: self nout=1; other_inv=true: other nin=nout_intrinsic=1.
        // So series is valid: 1==1. Result: nin=self.nin=N, nout=other.nout=N → UnitMap(N).
        //
        // For self_inv=true: self nin=1; other_inv=false: other nin=N.
        // self_inv=true: self nout=N; other nin=N. Series: N==N ✓.
        // Result: nin=self.nin=1, nout=other.nout=1 → UnitMap(1).
        let result_nax = if self_inv { 1 } else { self.intrinsic_nin() };

        Some(Box::new(UnitMap::within_limit(result_nax)))
    }

    fn rate(&self, at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, at, ax1, ax2)?;
        super::rate::numeric_rate(self, at, ax1, ax2)
    }

    fn equal(&self, other: &dyn Mapping) -> bool {
        let Some(other_rm) = other.as_any().downcast_ref::<RateMap>() else {
            return false;
        };

        // Check dimensions match.
        if self.nin() != other_rm.nin() || self.nout() != other_rm.nout() {
            return false;
        }

        // For RateMap, Invert flags must be equal (from C Equal function).
        if self.inverted != other_rm.inverted {
            return false;
        }

        // Check axis indices.
        if self.ax1 != other_rm.ax1 || self.ax2 != other_rm.ax2 {
            return false;
        }

        // Check encapsulated mappings are equal.
        self.map.equal(other_rm.map.as_ref())
    }

    fn has_forward(&self) -> bool {
        // When not inverted, forward is defined (rate computation).
        // When inverted, forward is NOT defined.
        !self.inverted
    }

    fn has_inverse(&self) -> bool {
        // When not inverted, inverse is NOT defined.
        // When inverted, inverse IS defined (rate computation).
        self.inverted
    }

    fn dump_tran_flags(&self) -> (bool, bool) {
        // C passes (1, 0) to astInitMapping (ratemap.c).
        (true, false)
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

    fn clone_box(&self) -> DynMapping {
        Box::new(self.clone())
    }

    fn map_split_zero_based(
        &self,
        in_axes: &[usize],
    ) -> AstResult<Option<(Vec<usize>, DynMapping)>> {
        // C allocates the returned output indices with astMalloc, which
        // gives NULL for none, so an empty selection gives no split.
        if in_axes.is_empty() {
            return Ok(None);
        }
        // Mirrors ratemap.c::MapSplit (~line 819). The C body first calls
        // the parent (default) impl, then a per-class fallback that ONLY
        // succeeds when the RateMap is not inverted (the inverse direction
        // is undefined for a RateMap). The encapsulated mapping is split
        // by `in_axes`; success requires that the differentiation input
        // axis (this->iin / Rust ax2) is among the kept inputs and the
        // differentiated output axis (this->iout / Rust ax1) is among the
        // kept outputs of the resulting sub-mapping.
        // An input out of range is AST__AXIIN from the parent's MapSplit.
        if let Some(r) = crate::mappings::helpers::base_map_split(self, in_axes)? {
            return Ok(Some(r));
        }
        if self.inverted {
            return Ok(None);
        }

        // Put the encapsulated mapping in its construction-snapshot
        // orientation (C: astSetInvert(emap, this->invert)).
        let emap_child = self.map.as_ref();
        let emap_view: DynMapping = if emap_child.is_inverted() != self.invert_snapshot {
            let mut tmp = emap_child.clone_box();
            tmp.invert();
            tmp
        } else {
            emap_child.clone_box()
        };

        // Split the encapsulated mapping by the requested inputs (0-based,
        // matching this protected method's encoding).
        let Some((eres, remap)) = emap_view.map_split_zero_based(in_axes)? else {
            return Ok(None);
        };

        // C's iin/iout are 0-based; Rust ax2/ax1 are 1-based. Convert
        // to 0-based for the position lookups.
        let iin_0 = self.ax2 - 1;
        let iout_0 = self.ax1 - 1;

        // ax2_new: position of the differentiation input in the kept-input
        // list (0-based). Must be present.
        let Some(ax2_new) = in_axes.iter().position(|&x| x == iin_0) else {
            return Ok(None);
        };
        // ax1_new: position of the differentiated output in the sub-mapping's
        // output list (0-based). Must be present.
        let Some(ax1_new) = eres.iter().position(|&x| x == iout_0) else {
            return Ok(None);
        };

        // RateMap::new takes 1-based axis indices.
        let new_rm = RateMap::new(remap, ax1_new + 1, ax2_new + 1)?;
        Ok(Some((vec![0], Box::new(new_rm))))
    }
}

impl Serializable for RateMap {
    fn class_name(&self) -> &'static str {
        "RateMap"
    }

    fn to_node(&self) -> AstResult<Node> {
        let mut node = Node::new(self.class_name());
        node.class_comment = Some("Differential Mapping".to_string());
        write_mapping_base(&mut node, self)?;

        // The 0-based input (ax2) and output (ax1) axes, and the
        // encapsulated Mapping's Invert flag, each set when not zero.
        let iin = (self.ax2 - 1) as i64;
        node.write_int("IIn", iin != 0, false, iin, "Index of Mapping input");
        let iout = (self.ax1 - 1) as i64;
        node.write_int("IOut", iout != 0, false, iout, "Index of Mapping output");
        let inv = self.invert_snapshot;
        node.write_int(
            "Inv",
            inv,
            false,
            i64::from(inv),
            if inv {
                "Mapping used in inverse direction"
            } else {
                "Mapping used in forward direction"
            },
        );

        // Encapsulated mapping as a nested object.
        let map_node = self.map.to_node()?;
        node.push_object(
            "Map",
            map_node,
            Some("Mapping to be differentiated".to_string()),
        );

        Ok(node)
    }

    fn from_node(node: &Node) -> AstResult<Self> {
        // Each class's items come from its own part of the description, as
        // C's loaders read them through astReadClassData (channel.c).
        let whole = node;
        let node = &whole.section("RateMap");
        let base = read_mapping_base(whole);

        // The 0-based axis indices, the first by default.
        let iin = node.get_int("IIn", 0);
        let iout = node.get_int("IOut", 0);

        // The encapsulated mapping's invert flag. The Mapping part has an
        // `Inv` item of its own, the Mapping's inverse flag, which the
        // RateMap part keeps apart.
        let inv_snapshot = node.get_int("Inv", 0) != 0;

        // The encapsulated Mapping, which must be there and be a Mapping,
        // and whose input and output the axis indices must select, as
        // ratemap.c `astLoadRateMap` checks. It is kept in the orientation
        // it was serialized in — its own `Invert` flag is independent of the
        // RateMap's `Inv` direction record (C `ratemap.c` stores `this->map`
        // as loaded and `this->invert` separately; the two are only
        // reconciled transiently inside Transform/Rate via astSetInvert, not
        // at load). Flipping the child here to match `inv_snapshot` would
        // discard the child's stored orientation — losing, e.g., an inner
        // `CmpMap`'s `Invert=1` on round-trip.
        let class = &whole.class;
        let (map, nin, nout) = crate::serial::check_loaded_map(
            node.get_object("Map"),
            inv_snapshot,
            class,
            "encapsulated Mapping",
        )?;
        for (which, index, n) in [("input", iin, nin), ("output", iout, nout)] {
            if !usize::try_from(index).is_ok_and(|i| i < n) {
                return Err(AstError::new(
                    ErrorCode::Lderr,
                    format!(
                        "astLoad({class}): The {which} axis ({}) read for a {class} is out of \
                         range - it should be in the range 1 to {n}.",
                        index.saturating_add(1)
                    ),
                ));
            }
        }
        crate::serial::check_loaded_coords(class, &base, nin, 1)?;

        // The 1-based output and input axes.
        let ax1 = iout as usize + 1;
        let ax2 = iin as usize + 1;

        let mut rm = Self {
            map,
            ax1,
            ax2,
            inverted: false,
            simplified: SimplifiedRecord::default(),
            ident: None,
            id: Default::default(),
            mapping_flags: crate::mappings::MappingFlags::default(),
            invert_snapshot: inv_snapshot,
        };

        if base.inverted {
            rm.invert();
        }

        rm.set_has_been_simplified(base.has_been_simplified);
        Ok(rm)
    }
}
