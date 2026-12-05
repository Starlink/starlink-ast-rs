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
//! - an Ellipse is drawn on the plane tangent to the sphere at its center
//!   (the orthographic, or SIN, projection), its major axis at the position
//!   angle east of north;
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

use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, PI};
use std::fmt;
use std::sync::OnceLock;

use cdshealpix::sph_geom::Polygon;
use cdshealpix::sph_geom::coo3d::{Coo3D, LonLat};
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

/// The NESTED indices at `order` of the HEALPix cells whose centers the
/// area of STC-S document `text` contains.
pub fn center_rule_cells(text: &str, order: u8) -> Result<BTreeSet<u64>, OracleError> {
    // The trim removes the newline ending the file, which the crate's
    // grammar does not allow.
    let stc = match Stc::parse::<nom::error::VerboseError<&str>>(text.trim()) {
        Ok(("", stc)) => stc,
        Ok((rem, _)) => return Err(OracleError::Parse(format!("{rem:?} remains"))),
        Err(e) => return Err(OracleError::Parse(e.to_string())),
    };
    let StcVisitResult { space, .. } = stc.accept(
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
}

impl CenterRule {
    /// A visitor for the cells at `order`.
    pub fn new(order: u8) -> Self {
        Self {
            order,
            scale: 1.0_f64.to_radians(),
        }
    }

    /// The cells at the visitor's order whose centers `pred` holds.
    fn cells(&self, pred: &Pred) -> BTreeSet<u64> {
        centers(self.order)
            .iter()
            .zip(0u64..)
            .filter(|((lon, lat, p), _)| pred(*lon, *lat, *p))
            .map(|(_, h)| h)
            .collect()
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
        let (lon0, lat0) = self.center("Ellipse", ellipse.center())?;
        let (sa, sb) = (
            self.rad(ellipse.radius_a()).sin(),
            self.rad(ellipse.radius_b()).sin(),
        );
        // The position angle is from north through east; the projected
        // coordinates are rotated so that the major axis lies along the
        // first.
        let theta = FRAC_PI_2 - ellipse.pos_angle().to_radians();
        let (st, ct) = theta.sin_cos();
        let (slat0, clat0) = lat0.sin_cos();
        Ok(Box::new(move |lon, lat, _| {
            let dl = lon - lon0;
            let (sdl, cdl) = dl.sin_cos();
            let (sl, cl) = lat.sin_cos();
            // Only the hemisphere facing the center is projected.
            if slat0 * sl + clat0 * cl * cdl <= 0.0 {
                return false;
            }
            let x = cl * sdl;
            let y = sl * clat0 - cl * slat0 * cdl;
            let (u, v) = (x * ct + y * st, -x * st + y * ct);
            (u / sa).powi(2) + (v / sb).powi(2) <= 1.0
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
