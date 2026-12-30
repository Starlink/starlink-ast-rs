// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A center-rule oracle for the Moc of an STC-S document.
//!
//! A Moc made with MinOrder equal to MaxOrder holds a cell when the cell's
//! center is inside the Region.
//! [`center_rule_cells`] finds those cells independently of AST: it parses
//! the document with the CDS `stc-s` crate, builds a predicate on the sphere
//! for its space sub-phrase with plain spherical geometry, and evaluates the
//! predicate at the center of every HEALPix cell of the order.
//! Comparing the two cell for cell checks every cell, the ones near the
//! boundary included, which a comparison with an overlap-rule MOC cannot.
//!
//! Each shape is the one AST's STC-S reader builds:
//! - a Circle holds the points whose angular distance from its center is at
//!   most its radius;
//! - an Ellipse holds the points whose offset from its center, resolved
//!   into the distance along the great circle of its major axis (which
//!   leaves the center at the position angle east of north) and the
//!   distance across it, lies within the ellipse of its two semi-axes;
//! - a Box is bounded by four great circles, each through the point half a
//!   size from the center along a cardinal bearing and perpendicular to
//!   that bearing;
//! - a Polygon is the `cdshealpix` crate's spherical polygon with
//!   great-circle edges;
//! - a PositionInterval is the union of its longitude and latitude zones;
//! - Not, Union and Intersection are the negation, the union and the
//!   intersection, and Difference is the symmetric difference, the points
//!   in exactly one of its two regions, which is how AST reads it.
//!
//! A construct the oracle does not model, a frame other than ICRS, a flavor
//! other than spherical 2-d and a unit other than an angle are errors, so a
//! document the oracle cannot judge is never compared against a guess.
//!
//! [`cds_bracket`] gives the bounds a center-rule Moc lies between: the
//! cells the CDS crates find fully inside the document's region, each of
//! whose centers is inside, and the cells they find overlapping it, which
//! hold every cell whose center is inside.
//! It walks the document as the `moc` crate's `stcs2moc` does, calling the
//! same `cdshealpix` coverage functions with the same parameters, and keeps
//! the flag each cell of the coverage carries, which `stcs2moc` drops.
//! The overlap set is then `stcs2moc`'s MOC.
//! The full-in set is sound but not the largest: a Circle's approximate
//! coverage flags as full a subset of the cells the exact full-in coverage
//! of the same cone finds.
//! It shares [`center_rule_cells`]'s frame rule and its unit scaling
//! through `checked_scale`, and it refuses in addition what the crate's
//! coverage functions refuse: every Box, longitudes outside a turn,
//! latitudes beyond a pole, and radius or ellipse values outside the
//! crate's bounds.
//! It differs from `stcs2moc` itself in the units and frames it accepts
//! (it takes arcminutes and arcseconds and refuses an unknown frame, where
//! `stcs2moc` refuses non-degree units and assumes ICRS for one), so the
//! bracket test pins its overlap set to `stcs2moc`'s MOC on every
//! `moc=<order>` row and a mismatch fails there.

use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, PI};
use std::fmt;
use std::sync::OnceLock;

use cdshealpix::nested::bmoc::BMOC;
use cdshealpix::nested::{
    box_coverage, cone_coverage_approx_custom, cone_coverage_centers,
    elliptical_cone_coverage_custom, polygon_coverage, zone_coverage,
};
use cdshealpix::sph_geom::Polygon;
use cdshealpix::sph_geom::coo3d::{Coo3D, LonLat};
use moc::moc::range::RangeMOC;
use moc::qty::Hpx;
use starlink_ast::regions::Moc;
use stc_s::Stc;
use stc_s::space::common::region::{
    BoxParams, CircleParams, ConvexParams, EllipseParams, PolygonParams,
};
use stc_s::space::common::{FillFrameRefposFlavor, Flavor, Frame, FromPosToVelocity, SpaceUnit};
use stc_s::space::position::Position;
use stc_s::space::positioninterval::PositionInterval;
use stc_s::visitor::impls::donothing::VoidVisitor;
use stc_s::visitor::{CompoundVisitor, SpaceVisitor, StcVisitResult};

/// A predicate on the sphere: whether the point at longitude and latitude
/// in radians, whose unit vector is the third argument, is inside an area.
pub type Pred = Box<dyn Fn(f64, f64, [f64; 3]) -> bool>;

/// Why the oracle cannot give the cells of a document.
#[derive(Debug, Clone, PartialEq)]
pub enum OracleError {
    /// The `stc-s` crate does not parse the whole document.
    Parse(String),
    /// The document has no space sub-phrase.
    NoSpace,
    /// The space sub-phrase is a Position, which has no area.
    NoArea,
    /// The frame or flavor of the space sub-phrase is not ICRS spherical
    /// 2-d.
    Frame(String),
    /// A construct the oracle does not model.
    Unsupported(String),
}

impl fmt::Display for OracleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OracleError::Parse(msg) => write!(f, "the stc-s crate does not parse it: {msg}"),
            OracleError::NoSpace => write!(f, "no space sub-phrase"),
            OracleError::NoArea => write!(f, "a Position has no area"),
            OracleError::Frame(what) => write!(f, "not an ICRS spherical 2-d frame: {what}"),
            OracleError::Unsupported(what) => write!(f, "not supported by the oracle: {what}"),
        }
    }
}

impl std::error::Error for OracleError {}

/// STC-S document `text` parsed by the `stc-s` crate.
fn parse(text: &str) -> Result<Stc, OracleError> {
    // The trim removes the newline ending the file, which the crate's
    // grammar does not allow. The type argument is the error type, and `()`
    // is one that needs no dependency on the crate's own parser library.
    match Stc::parse::<()>(text.trim()) {
        Ok(("", stc)) => Ok(stc),
        Ok((rem, _)) => Err(OracleError::Parse(format!("{rem:?} remains"))),
        Err(e) => Err(OracleError::Parse(e.to_string())),
    }
}

/// The NESTED indices at `order` of the HEALPix cells whose centers the
/// area of STC-S document `text` contains.
pub fn center_rule_cells(text: &str, order: u8) -> Result<BTreeSet<u64>, OracleError> {
    let StcVisitResult { space, .. } = parse(text)?.accept(
        VoidVisitor,
        CenterRule::new(order),
        VoidVisitor,
        VoidVisitor,
    );
    space.unwrap_or(Err(OracleError::NoSpace))
}

/// The cells of `moc` flattened to NESTED indices at `order`, which must be
/// no shallower than any cell of the Moc.
pub fn flat_cells(moc: &Moc, order: u8) -> BTreeSet<u64> {
    let n = moc.moc_length().expect("the Moc has a length");
    let mut cells = BTreeSet::new();
    for i in 0..n {
        let (o, npix) = moc
            .get_cell(i32::try_from(i).expect("cell index fits"))
            .expect("cell exists");
        let o = u32::try_from(o).expect("order is not negative");
        assert!(
            o <= u32::from(order),
            "a cell at order {o} is deeper than {order}"
        );
        let shift = 2 * (u32::from(order) - o);
        let npix = u64::try_from(npix).expect("npix is not negative");
        cells.extend((npix << shift)..((npix + 1) << shift));
    }
    cells
}

/// The center of a HEALPix cell: longitude and latitude in radians and the
/// unit vector.
type Center = (f64, f64, [f64; 3]);

/// The centers of every cell at `order`, in NESTED order, computed once per
/// process.
fn centers(order: u8) -> &'static [Center] {
    static CENTERS: [OnceLock<Vec<Center>>; 30] = [const { OnceLock::new() }; 30];
    CENTERS[usize::from(order)].get_or_init(|| {
        (0..12u64 << (2 * u32::from(order)))
            .map(|h| {
                let (lon, lat) = cdshealpix::nested::center(order, h);
                (lon, lat, unit(lon, lat))
            })
            .collect()
    })
}

/// The unit vector at longitude `lon` and latitude `lat` in radians.
fn unit(lon: f64, lat: f64) -> [f64; 3] {
    let (sl, cl) = lon.sin_cos();
    let (sb, cb) = lat.sin_cos();
    [cb * cl, cb * sl, sb]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(a: [f64; 3]) -> [f64; 3] {
    let n = dot(a, a).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}

/// The point at angular distance `d` from (`lon0`, `lat0`) along bearing
/// `bearing` (0 north, pi/2 east), all in radians.
fn destination(lon0: f64, lat0: f64, bearing: f64, d: f64) -> (f64, f64) {
    let lat = (lat0.sin() * d.cos() + lat0.cos() * d.sin() * bearing.cos()).asin();
    let lon = lon0 + (bearing.sin() * d.sin() * lat0.cos()).atan2(d.cos() - lat0.sin() * lat.sin());
    (lon, lat)
}

/// The visitor that turns a space sub-phrase into its predicate, and the
/// predicate into the cells whose centers it holds at its order.
pub struct CenterRule {
    /// The order whose cells are evaluated.
    order: u8,
    /// Radians per unit of the space sub-phrase's values.
    scale: f64,
    /// The cells whose centers are evaluated: every cell at `order`, or
    /// the listed ones.
    candidates: Option<Vec<u64>>,
}

impl CenterRule {
    /// A visitor for the cells at `order`.
    pub fn new(order: u8) -> Self {
        Self {
            order,
            scale: 1.0_f64.to_radians(),
            candidates: None,
        }
    }

    /// A visitor that evaluates only the listed cells at `order`.
    fn among(order: u8, candidates: Vec<u64>) -> Self {
        Self {
            candidates: Some(candidates),
            ..Self::new(order)
        }
    }

    /// The candidate cells whose centers `pred` holds.
    fn cells(&self, pred: &Pred) -> BTreeSet<u64> {
        match &self.candidates {
            None => centers(self.order)
                .iter()
                .zip(0u64..)
                .filter(|((lon, lat, p), _)| pred(*lon, *lat, *p))
                .map(|(_, h)| h)
                .collect(),
            Some(listed) => listed
                .iter()
                .copied()
                .filter(|&h| {
                    let (lon, lat) = cdshealpix::nested::center(self.order, h);
                    pred(lon, lat, unit(lon, lat))
                })
                .collect(),
        }
    }

    /// A value of the space sub-phrase in radians.
    fn rad(&self, v: f64) -> f64 {
        v * self.scale
    }

    /// The center of a shape, `pos[0..2]`, in radians.
    fn center(&self, shape: &str, pos: &[f64]) -> Result<(f64, f64), OracleError> {
        match pos {
            [lon, lat] => Ok((self.rad(*lon), self.rad(*lat))),
            _ => Err(OracleError::Unsupported(format!(
                "a {shape} center of {} values",
                pos.len()
            ))),
        }
    }
}

/// The radians per unit of `post`'s space unit, checking that `pre` is an
/// ICRS spherical 2-d frame.
fn checked_scale(
    pre: &FillFrameRefposFlavor,
    post: &FromPosToVelocity,
) -> Result<f64, OracleError> {
    let frame = pre.frame();
    if frame != Frame::ICRS {
        return Err(OracleError::Frame(format!("{frame:?}")));
    }
    if let Some(flavor) = pre.flavor()
        && flavor != Flavor::Spher2
    {
        return Err(OracleError::Frame(format!("{flavor:?}")));
    }
    let Some(units) = &post.unit else {
        return Ok(1.0_f64.to_radians());
    };
    let degrees = |u: &SpaceUnit| match u {
        SpaceUnit::Deg => Ok(1.0_f64),
        SpaceUnit::Arcmin => Ok(1.0 / 60.0),
        SpaceUnit::Arcsec => Ok(1.0 / 3600.0),
        other => Err(OracleError::Unsupported(format!("the unit {other:?}"))),
    };
    let mut scale = None;
    for u in units {
        let s = degrees(u)?;
        if scale.is_some_and(|prev| prev != s) {
            return Err(OracleError::Unsupported(format!("mixed units {units:?}")));
        }
        scale = Some(s);
    }
    Ok(scale.unwrap_or(1.0).to_radians())
}

impl CompoundVisitor for CenterRule {
    type Value = Pred;
    type Error = OracleError;

    fn visit_allsky(&mut self) -> Result<Pred, OracleError> {
        Ok(Box::new(|_, _, _| true))
    }

    fn visit_circle(&mut self, circle: &CircleParams) -> Result<Pred, OracleError> {
        let (lon0, lat0) = self.center("Circle", circle.center())?;
        let c = unit(lon0, lat0);
        let r = self.rad(circle.radius());
        Ok(Box::new(move |_, _, p| {
            let x = cross(c, p);
            dot(x, x).sqrt().atan2(dot(c, p)) <= r
        }))
    }

    fn visit_ellipse(&mut self, ellipse: &EllipseParams) -> Result<Pred, OracleError> {
        // AST's Ellipse on a sky frame, as `ellipse.c`'s `Transform` tests it
        // with `skyframe.c`'s `ResolvePoints`.
        let (lon0, lat0) = self.center("Ellipse", ellipse.center())?;
        let (a, b) = (self.rad(ellipse.radius_a()), self.rad(ellipse.radius_b()));
        // The end of the major axis: distance `a` from the center along the
        // position angle, east of north.
        let (lon1, lat1) = destination(lon0, lat0, ellipse.pos_angle().to_radians(), a);
        let v1 = unit(lon0, lat0);
        let n1 = cross(unit(lon1, lat1), v1);
        if dot(n1, n1) <= 0.0 {
            // The major axis has no direction, and no point is resolved.
            return Ok(Box::new(|_, _, _| false));
        }
        // `n1` is the pole of the major axis's great circle, and `v5` the
        // point on it a quarter turn from the center towards the axis's end.
        let n1 = normalize(n1);
        let v5 = cross(v1, n1);
        Ok(Box::new(move |_, _, p| {
            let n2 = cross(p, n1);
            if dot(n2, n2) <= 0.0 {
                // The point is a pole of the major axis, with no foot on it.
                return false;
            }
            // `v4` is the foot of the great circle through `p` perpendicular
            // to the major axis; `px` is the signed distance along the axis
            // from the center to the foot, and `py` the distance from the
            // foot to `p`.
            let v4 = cross(n1, normalize(n2));
            let px = dot(v4, v5).atan2(dot(v4, v1));
            let py = dot(p, n1).atan2(dot(p, v4));
            (px / a).powi(2) + (py / b).powi(2) <= 1.0
        }))
    }

    fn visit_box(&mut self, skybox: &BoxParams) -> Result<Pred, OracleError> {
        let (lon0, lat0) = self.center("Box", skybox.center())?;
        let [w, h] = skybox.bsize() else {
            return Err(OracleError::Unsupported(format!(
                "a Box of {} sizes",
                skybox.bsize().len()
            )));
        };
        let (w, h) = (self.rad(*w), self.rad(*h));
        let c = unit(lon0, lat0);
        // For each edge, `e` is the point half a size from the center along
        // a cardinal bearing and `t` the tangent there pointing away from
        // the center: the normal of the great circle through `e`
        // perpendicular to the bearing.
        let normals: Vec<[f64; 3]> = [
            (FRAC_PI_2, w / 2.0),
            (-FRAC_PI_2, w / 2.0),
            (0.0, h / 2.0),
            (PI, h / 2.0),
        ]
        .into_iter()
        .map(|(bearing, d)| {
            let (lon, lat) = destination(lon0, lat0, bearing, d);
            let e = unit(lon, lat);
            cross(normalize(cross(c, e)), e)
        })
        .collect();
        Ok(Box::new(move |_, _, p| {
            normals.iter().all(|t| dot(*t, p) <= 0.0)
        }))
    }

    fn visit_polygon(&mut self, polygon: &PolygonParams) -> Result<Pred, OracleError> {
        let pos = polygon.vertices();
        if !pos.len().is_multiple_of(2) {
            return Err(OracleError::Unsupported(format!(
                "a Polygon of {} values",
                pos.len()
            )));
        }
        let vertices: Vec<LonLat> = pos
            .chunks(2)
            .map(|v| LonLat {
                lon: self.rad(v[0]),
                lat: self.rad(v[1]),
            })
            .collect();
        let poly = Polygon::new(vertices.into_boxed_slice());
        Ok(Box::new(move |lon, lat, _| {
            poly.contains(&Coo3D::from_sph_coo(lon, lat))
        }))
    }

    fn visit_convex(&mut self, _convex: &ConvexParams) -> Result<Pred, OracleError> {
        Err(OracleError::Unsupported("Convex".to_string()))
    }

    fn visit_not(&mut self, a: Pred) -> Result<Pred, OracleError> {
        Ok(Box::new(move |lon, lat, p| !a(lon, lat, p)))
    }

    fn visit_union(&mut self, preds: Vec<Pred>) -> Result<Pred, OracleError> {
        Ok(Box::new(move |lon, lat, p| {
            preds.iter().any(|f| f(lon, lat, p))
        }))
    }

    fn visit_intersection(&mut self, preds: Vec<Pred>) -> Result<Pred, OracleError> {
        Ok(Box::new(move |lon, lat, p| {
            preds.iter().all(|f| f(lon, lat, p))
        }))
    }

    fn visit_difference(&mut self, a: Pred, b: Pred) -> Result<Pred, OracleError> {
        // The STC-S reader makes a Difference a CmpRegion with the XOR
        // operator (stcschan.c, MakeSpaceRegion).
        Ok(Box::new(move |lon, lat, p| {
            a(lon, lat, p) != b(lon, lat, p)
        }))
    }
}

impl SpaceVisitor for CenterRule {
    type Value = BTreeSet<u64>;
    type Error = OracleError;
    type C = CenterRule;

    fn new_compound_visitor(
        &self,
        pre: &FillFrameRefposFlavor,
        post: &FromPosToVelocity,
    ) -> Result<CenterRule, OracleError> {
        Ok(CenterRule {
            order: self.order,
            scale: checked_scale(pre, post)?,
            candidates: None,
        })
    }

    fn visit_position_simple(self, _position: &Position) -> Result<Self::Value, OracleError> {
        Err(OracleError::NoArea)
    }

    fn visit_position_interval(
        mut self,
        interval: &PositionInterval,
    ) -> Result<Self::Value, OracleError> {
        self.scale = checked_scale(&interval.pre, &interval.post)?;
        let limits = &interval.lo_hi_limits;
        if limits.is_empty() || !limits.len().is_multiple_of(4) {
            return Err(OracleError::Unsupported(format!(
                "a PositionInterval of {} limits",
                limits.len()
            )));
        }
        let mut zones = Vec::new();
        for g in limits.chunks(4) {
            let [lo_lon, lo_lat, hi_lon, hi_lat] = [g[0], g[1], g[2], g[3]].map(|v| self.rad(v));
            if hi_lon < lo_lon || hi_lat < lo_lat {
                return Err(OracleError::Unsupported(format!(
                    "a PositionInterval zone with an upper limit below its lower one: {g:?}"
                )));
            }
            // Cell centers have longitudes in [0, 2 pi); a zone outside that
            // range would need wrapping.
            if lo_lon < 0.0 || hi_lon > 2.0 * PI {
                return Err(OracleError::Unsupported(format!(
                    "a PositionInterval zone outside longitudes 0 to 360 degrees: {g:?}"
                )));
            }
            zones.push([lo_lon, lo_lat, hi_lon, hi_lat]);
        }
        let pred: Pred = Box::new(move |lon, lat, _| {
            zones
                .iter()
                .any(|z| z[0] <= lon && lon <= z[2] && z[1] <= lat && lat <= z[3])
        });
        Ok(self.cells(&pred))
    }

    fn visit_allsky(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }

    fn visit_circle(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }

    fn visit_ellipse(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }

    fn visit_box(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }

    fn visit_polygon(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }

    fn visit_convex(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }

    fn visit_not(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }

    fn visit_union(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }

    fn visit_intersection(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }

    fn visit_difference(self, pred: Pred) -> Result<Self::Value, OracleError> {
        Ok(self.cells(&pred))
    }
}

/// A MOC of HEALPix cells, as the `moc` crate holds it.
pub type HpxMoc = RangeMOC<u64, Hpx<u64>>;

/// The CDS full-in and overlap sets of STC-S document `text` at `order`:
/// the cells the CDS crates find fully inside the document's region, and
/// those they find overlapping it.
pub fn cds_bracket(text: &str, order: u8) -> Result<(HpxMoc, HpxMoc), OracleError> {
    let StcVisitResult { space, .. } = parse(text)?.accept(
        VoidVisitor,
        CdsBracket::new(order),
        VoidVisitor,
        VoidVisitor,
    );
    let bmoc = space.unwrap_or(Err(OracleError::NoSpace))?;
    // Each cell of the coverage stands for the cells at `order` it holds.
    Ok((bmoc_moc(&bmoc, order, true), bmoc_moc(&bmoc, order, false)))
}

/// The cells of `bmoc` as a Moc at `order`, the fully inside ones alone
/// if `full_only`.
fn bmoc_moc(bmoc: &BMOC, order: u8, full_only: bool) -> HpxMoc {
    RangeMOC::from_cells(
        order,
        bmoc.into_iter()
            .filter(|cell| cell.is_full || !full_only)
            .map(|cell| (cell.depth, cell.hash)),
        None,
    )
}

/// The cells at `order` of STC-S document `text` that the CDS bracket
/// settles as fully inside, with those of its overlap band whose centers
/// the document's predicate holds.
/// This is the center rule evaluated at the band's cells alone; only the
/// band, the overlap set less the full-in set, is flattened.
/// It fails where the bracket does.
pub fn center_rule_band_cells(text: &str, order: u8) -> Result<HpxMoc, OracleError> {
    let (full, overlap) = cds_bracket(text, order)?;
    let band = range_cells(&overlap.minus(&full), order);
    let StcVisitResult { space, .. } = parse(text)?.accept(
        VoidVisitor,
        CenterRule::among(order, band),
        VoidVisitor,
        VoidVisitor,
    );
    let cells = space.unwrap_or(Err(OracleError::NoSpace))?;
    Ok(RangeMOC::from_fixed_depth_cells(order, cells.into_iter(), None).or(&full))
}

/// The cells at `order` of STC-S document `text` that the CDS crates
/// select by cell center.
/// The CDS crates have a center mode for cones alone, so a document with
/// any other shape is refused.
pub fn cds_center_cells(text: &str, order: u8) -> Result<HpxMoc, OracleError> {
    let StcVisitResult { space, .. } =
        parse(text)?.accept(VoidVisitor, CdsCenter::new(order), VoidVisitor, VoidVisitor);
    space.unwrap_or(Err(OracleError::NoSpace))
}

/// The cells of `moc` as a range MOC at `order`, which must be no
/// shallower than any cell of the Moc.
pub fn moc_ranges(moc: &Moc, order: u8) -> HpxMoc {
    let n = moc.moc_length().expect("the Moc has a length");
    let cells = (0..n).map(|i| {
        let (o, npix) = moc
            .get_cell(i32::try_from(i).expect("cell index fits"))
            .expect("cell exists");
        let o = u8::try_from(o).expect("order fits in a u8");
        assert!(o <= order, "a cell at order {o} is deeper than {order}");
        (o, u64::try_from(npix).expect("npix is not negative"))
    });
    RangeMOC::from_cells(order, cells, None)
}

/// The visitor that turns a space sub-phrase into the CDS coverage of its
/// region, as the `moc` crate's `stcs2moc` makes it.
// It mirrors `Stc2Moc` in moc 0.19.3's `src/deser/stcs.rs`, which is
// private, so the flags of its coverage cannot be had from the crate.
pub struct CdsBracket {
    /// The order of the coverage.
    depth: u8,
    /// Radians per unit of the space sub-phrase's values.
    scale: f64,
}

/// The order below the coverage's at which a Circle's and an Ellipse's
/// coverage is computed, the default `stcs2moc` uses.
const CDS_DELTA_DEPTH: u8 = 2;

impl CdsBracket {
    /// A visitor for the coverage at `order`.
    pub fn new(order: u8) -> Self {
        Self {
            depth: order,
            scale: 1.0_f64.to_radians(),
        }
    }

    /// The same visitor with the values of the space sub-phrase in `scale`
    /// radians.
    fn with_scale(&self, scale: f64) -> Self {
        Self {
            depth: self.depth,
            scale,
        }
    }

    /// A longitude of the space sub-phrase in radians, a full turn taken as
    /// zero, refused outside a turn.
    fn lon(&self, v: f64) -> Result<f64, OracleError> {
        let lon = v * self.scale;
        let lon = if lon == 2.0 * PI { 0.0 } else { lon };
        if (0.0..2.0 * PI).contains(&lon) {
            Ok(lon)
        } else {
            Err(OracleError::Unsupported(format!(
                "the longitude {v}, outside a turn"
            )))
        }
    }

    /// A latitude of the space sub-phrase in radians, refused beyond a pole.
    fn lat(&self, v: f64) -> Result<f64, OracleError> {
        let lat = v * self.scale;
        if (-FRAC_PI_2..=FRAC_PI_2).contains(&lat) {
            Ok(lat)
        } else {
            Err(OracleError::Unsupported(format!(
                "the latitude {v}, beyond a pole"
            )))
        }
    }

    /// The center and radius of a Circle in radians, the radius refused
    /// unless between 0 and 180 degrees.
    fn cone(&self, circle: &CircleParams) -> Result<(f64, f64, f64), OracleError> {
        let (lon, lat) = self.center("Circle", circle.center())?;
        let r = circle.radius() * self.scale;
        if r <= 0.0 || r >= PI {
            return Err(OracleError::Unsupported(format!(
                "a Circle radius of {}, not between 0 and 180 degrees",
                circle.radius()
            )));
        }
        Ok((lon, lat, r))
    }

    /// The center of a shape, its first two values, in radians.
    fn center(&self, shape: &str, pos: &[f64]) -> Result<(f64, f64), OracleError> {
        match pos {
            [lon, lat, ..] => Ok((self.lon(*lon)?, self.lat(*lat)?)),
            _ => Err(OracleError::Unsupported(format!(
                "a {shape} center of {} values",
                pos.len()
            ))),
        }
    }
}

impl CompoundVisitor for CdsBracket {
    type Value = BMOC;
    type Error = OracleError;

    fn visit_allsky(&mut self) -> Result<BMOC, OracleError> {
        Ok(BMOC::new_allsky(self.depth))
    }

    fn visit_circle(&mut self, circle: &CircleParams) -> Result<BMOC, OracleError> {
        let (lon, lat, r) = self.cone(circle)?;
        Ok(cone_coverage_approx_custom(
            self.depth,
            CDS_DELTA_DEPTH,
            lon,
            lat,
            r,
        ))
    }

    fn visit_ellipse(&mut self, ellipse: &EllipseParams) -> Result<BMOC, OracleError> {
        let (lon, lat) = self.center("Ellipse", ellipse.center())?;
        let a = ellipse.radius_a() * self.scale;
        let b = ellipse.radius_b() * self.scale;
        // The position angle is in degrees whatever the unit of the sizes.
        let pa = ellipse.pos_angle().to_radians();
        // The crate takes the semi-major axis below a quarter turn, the
        // semi-minor one shorter than it and the position angle strictly
        // between 0 and 180 degrees.
        if a <= 0.0 || a >= FRAC_PI_2 || b <= 0.0 || b >= a || pa <= 0.0 || pa >= PI {
            return Err(OracleError::Unsupported(format!(
                "an Ellipse of axes {} and {} at {} degrees, outside the moc crate's bounds",
                ellipse.radius_a(),
                ellipse.radius_b(),
                ellipse.pos_angle()
            )));
        }
        Ok(elliptical_cone_coverage_custom(
            self.depth,
            CDS_DELTA_DEPTH,
            lon,
            lat,
            a,
            b,
            pa,
        ))
    }

    fn visit_box(&mut self, skybox: &BoxParams) -> Result<BMOC, OracleError> {
        // This is the CDS crate's box, as `stcs2moc` makes it, not the box
        // bounded by four great circles that the STC-S reader builds.
        // As moc 0.19.3 does, it takes the first size for both semi-axes
        // and for the position angle (cds-moc-rust issue 19), so the
        // semi-minor axis is never shorter than the semi-major one and
        // every Box is refused.
        let (lon, lat) = self.center("Box", skybox.center())?;
        let Some(&first) = skybox.bsize().first() else {
            return Err(OracleError::Unsupported("a Box with no size".to_string()));
        };
        let (mut a_v, mut b_v, mut pa_deg) = (first, first, first);
        if a_v < b_v {
            std::mem::swap(&mut a_v, &mut b_v);
            pa_deg = 90.0 - pa_deg;
        }
        let a = a_v * self.scale;
        let b = b_v * self.scale;
        let pa = pa_deg.to_radians();
        if a <= 0.0 || a >= FRAC_PI_2 || b <= 0.0 || b >= a || !(0.0..PI).contains(&pa) {
            return Err(OracleError::Unsupported(format!(
                "a Box of semi-axes {a_v} and {b_v} at {pa_deg} degrees, outside the moc crate's bounds"
            )));
        }
        Ok(box_coverage(self.depth, lon, lat, a, b, pa))
    }

    fn visit_polygon(&mut self, polygon: &PolygonParams) -> Result<BMOC, OracleError> {
        // A trailing odd value is ignored, as the crate pairs the values.
        let vertices = polygon
            .vertices()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| Ok((self.lon(v[0])?, self.lat(v[1])?)))
            .collect::<Result<Vec<(f64, f64)>, OracleError>>()?;
        Ok(polygon_coverage(self.depth, &vertices, true))
    }

    fn visit_convex(&mut self, _convex: &ConvexParams) -> Result<BMOC, OracleError> {
        Err(OracleError::Unsupported("Convex".to_string()))
    }

    fn visit_not(&mut self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc.not())
    }

    fn visit_union(&mut self, bmocs: Vec<BMOC>) -> Result<BMOC, OracleError> {
        bmocs
            .into_iter()
            .reduce(|acc, b| acc.or(&b))
            .ok_or_else(|| OracleError::Unsupported("a Union of no regions".to_string()))
    }

    fn visit_intersection(&mut self, bmocs: Vec<BMOC>) -> Result<BMOC, OracleError> {
        bmocs
            .into_iter()
            .reduce(|acc, b| acc.and(&b))
            .ok_or_else(|| OracleError::Unsupported("an Intersection of no regions".to_string()))
    }

    fn visit_difference(&mut self, a: BMOC, b: BMOC) -> Result<BMOC, OracleError> {
        // The moc crate takes a Difference for the symmetric difference, as
        // the STC-S reader does.
        Ok(a.xor(&b))
    }
}

impl SpaceVisitor for CdsBracket {
    type Value = BMOC;
    type Error = OracleError;
    type C = CdsBracket;

    fn new_compound_visitor(
        &self,
        pre: &FillFrameRefposFlavor,
        post: &FromPosToVelocity,
    ) -> Result<CdsBracket, OracleError> {
        Ok(CdsBracket {
            depth: self.depth,
            scale: checked_scale(pre, post)?,
        })
    }

    fn visit_position_simple(self, _position: &Position) -> Result<BMOC, OracleError> {
        Err(OracleError::NoArea)
    }

    fn visit_position_interval(mut self, interval: &PositionInterval) -> Result<BMOC, OracleError> {
        self.scale = checked_scale(&interval.pre, &interval.post)?;
        // The limits pair into corners, each lower corner followed by its
        // upper one; a trailing odd value or lone corner is ignored, as the
        // crate pairs them.
        let corners = interval
            .lo_hi_limits
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| Ok((self.lon(v[0])?, self.lat(v[1])?)))
            .collect::<Result<Vec<(f64, f64)>, OracleError>>()?;
        let bmoc = corners
            .as_chunks::<2>()
            .0
            .iter()
            .map(|z| zone_coverage(self.depth, z[0].0, z[0].1, z[1].0, z[1].1))
            .reduce(|acc, b| acc.or(&b))
            .unwrap_or_else(|| BMOC::new_empty(self.depth));
        Ok(bmoc)
    }

    fn visit_allsky(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }

    fn visit_circle(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }

    fn visit_ellipse(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }

    fn visit_box(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }

    fn visit_polygon(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }

    fn visit_convex(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }

    fn visit_not(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }

    fn visit_union(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }

    fn visit_intersection(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }

    fn visit_difference(self, bmoc: BMOC) -> Result<BMOC, OracleError> {
        Ok(bmoc)
    }
}

/// The visitor that turns a space sub-phrase into the Moc of the cells the
/// CDS crates select by center.
/// `cdshealpix` has a center mode for cones alone, so a Polygon, an
/// Ellipse, a Box, a Convex and a PositionInterval are refused.
pub struct CdsCenter {
    /// The visitor whose center, radius and scale checks this one shares.
    bracket: CdsBracket,
}

impl CdsCenter {
    /// A visitor for the cells at `order`.
    pub fn new(order: u8) -> Self {
        Self {
            bracket: CdsBracket::new(order),
        }
    }

    /// The refusal of a shape that has no center mode.
    fn refuse(shape: &str) -> OracleError {
        OracleError::Unsupported(format!("the CDS crates have no center mode for a {shape}"))
    }
}

impl CompoundVisitor for CdsCenter {
    type Value = HpxMoc;
    type Error = OracleError;

    fn visit_allsky(&mut self) -> Result<HpxMoc, OracleError> {
        let depth = self.bracket.depth;
        Ok(bmoc_moc(&BMOC::new_allsky(depth), depth, false))
    }

    fn visit_circle(&mut self, circle: &CircleParams) -> Result<HpxMoc, OracleError> {
        let depth = self.bracket.depth;
        let (lon, lat, r) = self.bracket.cone(circle)?;
        Ok(bmoc_moc(
            &cone_coverage_centers(depth, lon, lat, r),
            depth,
            false,
        ))
    }

    fn visit_ellipse(&mut self, _ellipse: &EllipseParams) -> Result<HpxMoc, OracleError> {
        Err(Self::refuse("Ellipse"))
    }

    fn visit_box(&mut self, _skybox: &BoxParams) -> Result<HpxMoc, OracleError> {
        Err(Self::refuse("Box"))
    }

    fn visit_polygon(&mut self, _polygon: &PolygonParams) -> Result<HpxMoc, OracleError> {
        Err(Self::refuse("Polygon"))
    }

    fn visit_convex(&mut self, _convex: &ConvexParams) -> Result<HpxMoc, OracleError> {
        Err(Self::refuse("Convex"))
    }

    fn visit_not(&mut self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc.not())
    }

    fn visit_union(&mut self, mocs: Vec<HpxMoc>) -> Result<HpxMoc, OracleError> {
        mocs.into_iter()
            .reduce(|acc, m| acc.or(&m))
            .ok_or_else(|| OracleError::Unsupported("a Union of no regions".to_string()))
    }

    fn visit_intersection(&mut self, mocs: Vec<HpxMoc>) -> Result<HpxMoc, OracleError> {
        mocs.into_iter()
            .reduce(|acc, m| acc.and(&m))
            .ok_or_else(|| OracleError::Unsupported("an Intersection of no regions".to_string()))
    }

    fn visit_difference(&mut self, a: HpxMoc, b: HpxMoc) -> Result<HpxMoc, OracleError> {
        // As in the bracket, a Difference is the symmetric difference.
        Ok(a.xor(&b))
    }
}

impl SpaceVisitor for CdsCenter {
    type Value = HpxMoc;
    type Error = OracleError;
    type C = CdsCenter;

    fn new_compound_visitor(
        &self,
        pre: &FillFrameRefposFlavor,
        post: &FromPosToVelocity,
    ) -> Result<CdsCenter, OracleError> {
        Ok(CdsCenter {
            bracket: self.bracket.with_scale(checked_scale(pre, post)?),
        })
    }

    fn visit_position_simple(self, _position: &Position) -> Result<HpxMoc, OracleError> {
        Err(OracleError::NoArea)
    }

    fn visit_position_interval(self, _interval: &PositionInterval) -> Result<HpxMoc, OracleError> {
        Err(Self::refuse("PositionInterval"))
    }

    fn visit_allsky(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }

    fn visit_circle(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }

    fn visit_ellipse(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }

    fn visit_box(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }

    fn visit_polygon(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }

    fn visit_convex(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }

    fn visit_not(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }

    fn visit_union(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }

    fn visit_intersection(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }

    fn visit_difference(self, moc: HpxMoc) -> Result<HpxMoc, OracleError> {
        Ok(moc)
    }
}

/// Up to ten cells of `cells` at `order`, each with its center in degrees.
pub fn cells_with_centers<'a>(cells: impl Iterator<Item = &'a u64>, order: u8) -> String {
    cells
        .take(10)
        .map(|&h| {
            let (lon, lat) = cdshealpix::nested::center(order, h);
            format!("{h} ({:.6}, {:.6})", lon.to_degrees(), lat.to_degrees())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The cells of `moc`, flattened to its depth, `order`.
pub fn range_cells(moc: &HpxMoc, order: u8) -> Vec<u64> {
    assert_eq!(moc.depth_max(), order, "the MOC is not at order {order}");
    moc.flatten_to_fixed_depth_cells().collect()
}
