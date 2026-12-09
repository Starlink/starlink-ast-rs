// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Moc: a region of the sky made of HEALPix cells, as the IVOA MOC
//! (Multi-Order Coverage) recommendation describes one (moc.c).
//!
//! A Moc holds a sorted list of disjoint ranges of HEALPix nested indices at
//! one order, its MaxOrder, in ICRS. Cells added at a lower order are stored
//! as the range of their descendants at MaxOrder, so a Moc's resolution is
//! fixed by MaxOrder. The normalized form, the list of NUNIQ values the MOC
//! recommendation describes, is derived from the ranges when it is needed.
//!
//! Like any Region, a Moc may be given another celestial coordinate system
//! through its FrameSet; its cells stay in ICRS, its base Frame. A Moc has no
//! uncertainty of its own; its default uncertainty is a Circle whose radius
//! is the resolution at MaxOrder.
//!
//! The per-class methods moc.c gives a Moc, and how they map here:
//!
//! - Architecture, each a trait method: `Transform` (through
//!   `reg_base_inside`), `Equal`, `RegBaseBox`, `RegBaseMesh`, `RegPins`,
//!   `RegTrace` and `GetDefUnc`. A Moc inherits region.c's `Simplify` and
//!   `GetBounded`.
//! - Ceremony: the attribute string dispatch (`MaxOrder`, `MaxRes`,
//!   `MinOrder`, `MinRes`, `MocArea`, `MocLength`, `MocType` are typed
//!   accessors), the copy constructor and destructor, and the dump and load
//!   functions.
//!
//! After finding the mesh points, `RegBaseMesh` walks round each perimeter
//! to order them (moc.c `meshdist`), which `RegTrace` interpolates along.
//!
//! The MOC forms are `add_moc_string`, `get_moc_string`, `add_moc_data`,
//! `get_moc_data` and `get_moc_header`, with the text reader and writer
//! (moc.c `astAddMocText` and `astGetMocText`) that MocChan shares.
//!
//! `add_region` and `add_pixel_mask` are moc.c `AddRegion` and
//! `AddPixelMask<X>`, with `PutCell`, `IncorporateCells`, `FindSkyAxes`,
//! `GetPixelArea` and `TestPixels`, and for the boundary descent of
//! `add_region`, `BoundaryMesh`, `BoundaryKeys`, `InBoundary`, `MeshLength`,
//! `MeshScale`, `UsedChildren`, `CellKey` and `ParentIndex`. Like C they map
//! the Region with `reg_map_region`, which does not simplify, since inside
//! the library `astMapRegion` is the unsimplifying `astMapRegion_`.

use std::cell::RefCell;

use crate::constants::{BAD_VALUE, PACKAGE_STRING};
use crate::coords::{PointSet, Points, PointsMut};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::fitschan::FitsChan;
use crate::frames::{
    AxisKind, DynFrame, Frame, FrameSet, SkyFrame, SkySystem, simplify_frame_via_mapping,
};
use crate::mappings::helpers::is_bad;
use crate::mappings::xphmap::HPXTOL;
use crate::mappings::{
    CmpMap, Composition, DynMapping, Mapping, MatrixMap, ShiftMap, UnitMap, ViaSimplify, WcsMap,
    WcsProjection,
};

use super::data::{RegionData, RegionGeometry};
use super::{
    CircleBuilder, CmpOperator, CmpRegion, DynRegion, PixelOper, PixelValue, PointList, Region,
};
use crate::frames::FrameRef;
use crate::mappings::{XphMap, XphProjection};

/// The highest HEALPix order a [`Moc`] may use.
// C: xphmap.h `AST__MXORDHPX`.
pub const MOC_MAX_ORDER: i32 = 27;

/// The Dec at the corners where three HEALPix cells meet (moc.c `THETAX`).
const THETAX: f64 = 0.729727656226966;

/// How far inside a cell its corners are taken to be, as a fraction of a
/// cell, to keep them off discontinuities (moc.c `HALF`).
const HALF: f64 = 0.49999;

const DPI: f64 = std::f64::consts::PI;
const DPIBY2: f64 = std::f64::consts::FRAC_PI_2;
const DD2R: f64 = DPI / 180.0;

/// The largest nested index at `order` (moc.c `MaxNpix`).
fn max_npix(order: i32) -> i64 {
    12 * (1_i64 << (2 * order)) - 1
}

/// The mean size of a cell at `order`, in arc-seconds (moc.c `OrderToRes`).
fn order_to_res(order: i32) -> f64 {
    if !(0..=MOC_MAX_ORDER).contains(&order) {
        return 0.0;
    }
    211076.29 / f64::from(1_i32 << order)
}

/// The order whose cells have about the size `res`, in arc-seconds (moc.c
/// `ResToOrder`). The divisor is C's literal for ln 2, to seven figures.
#[allow(clippy::approx_constant)]
fn res_to_order(res: f64) -> i32 {
    if res <= 0.0 {
        return 0;
    }
    (0.5 + crate::math::ln(211076.29 / res) / 0.6931472) as i32
}

/// The four corners of the HPX grid cell at `(ix, iy)`, [`HALF`] of a cell
/// from its center in each axis, in the order (−,−), (−,+), (+,+), (+,−).
fn grid_corners(ix: f64, iy: f64) -> [[f64; 2]; 4] {
    [(-HALF, -HALF), (-HALF, HALF), (HALF, HALF), (HALF, -HALF)].map(|(dx, dy)| [ix + dx, iy + dy])
}

/// The 1-based grid indices, in an HPX12 projection at `order`, of the cell
/// with nested index `nested`, or `(-1, -1)` for an index past the twelfth
/// facet (moc.c `NestedToXy`).
fn nested_to_xy(nested: i64, order: i32) -> (i32, i32) {
    let fi = nested >> (2 * order);
    if fi >= 12 {
        return (-1, -1);
    }
    let tj = nested & ((1_i64 << (2 * order)) - 1);
    let mut tx = (tj >> 1) & 0x5555555555555555;
    let mut ty = tj & 0x5555555555555555;
    tx = (tx | (tx >> 1)) & 0x3333333333333333;
    tx = (tx | (tx >> 2)) & 0x0F0F0F0F0F0F0F0F;
    tx = (tx | (tx >> 4)) & 0x00FF00FF00FF00FF;
    tx = (tx | (tx >> 8)) & 0x0000FFFF0000FFFF;
    tx = (tx | (tx >> 16)) & 0x00000000FFFFFFFF;
    ty = (ty | (ty >> 1)) & 0x3333333333333333;
    ty = (ty | (ty >> 2)) & 0x0F0F0F0F0F0F0F0F;
    ty = (ty | (ty >> 4)) & 0x00FF00FF00FF00FF;
    ty = (ty | (ty >> 8)) & 0x0000FFFF0000FFFF;
    ty = (ty | (ty >> 16)) & 0x00000000FFFFFFFF;
    let nppf = 1_i64 << order;
    let tx = nppf - 1 - tx;
    let fi = fi as i32;
    let (fx, fy) = if fi < 4 {
        (fi, fi + 1)
    } else if fi < 8 {
        (fi - 4, fi - 4)
    } else {
        (fi - 7, fi - 8)
    };
    (
        (tx + i64::from(fx) * nppf + 1) as i32,
        (ty + i64::from(fy) * nppf + 1) as i32,
    )
}

/// The nested index of the cell at 1-based grid indices `(ix, iy)` in an
/// HPX12 projection at `order`, or `i64::MAX` for a position off the
/// projection (moc.c `XyToNested`). A negative zero-based index is off the
/// grid, and is rejected because the divisions below round towards zero and
/// would put it in the first facet. The subtraction wraps as C's `int` does
/// for a saturated index.
fn xy_to_nested(order: i32, ix: i32, iy: i32) -> i64 {
    let nppf = 1_i32 << order;
    let ix = ix.wrapping_sub(1);
    let iy = iy.wrapping_sub(1);
    if ix < 0 || iy < 0 {
        return i64::MAX;
    }
    let mut fx = ix / nppf;
    let mut fy = iy / nppf;
    let mut tx = i64::from(ix) - i64::from(nppf) * i64::from(fx);
    let mut ty = i64::from(iy) - i64::from(nppf) * i64::from(fy);
    if fx == 4 && fy == 4 {
        fx = 0;
        fy = 0;
    }
    if !((0..5).contains(&fx) && (0..5).contains(&fy) && fx >= fy - 1 && fx <= fy + 1) {
        return i64::MAX;
    }
    let fi = if fx != 4 || fy != 4 {
        (fx + fy) / 2 + (fx - fy + 1) * 4
    } else {
        4
    };
    tx = i64::from(nppf) - 1 - tx;
    tx = (tx | (tx << 16)) & 0x0000FFFF0000FFFF;
    tx = (tx | (tx << 8)) & 0x00FF00FF00FF00FF;
    tx = (tx | (tx << 4)) & 0x0F0F0F0F0F0F0F0F;
    tx = (tx | (tx << 2)) & 0x3333333333333333;
    tx = (tx | (tx << 1)) & 0x5555555555555555;
    ty = (ty | (ty << 16)) & 0x0000FFFF0000FFFF;
    ty = (ty | (ty << 8)) & 0x00FF00FF00FF00FF;
    ty = (ty | (ty << 4)) & 0x0F0F0F0F0F0F0F0F;
    ty = (ty | (ty << 2)) & 0x3333333333333333;
    ty = (ty | (ty << 1)) & 0x5555555555555555;
    (i64::from(fi) << (2 * order)) | ty | (tx << 1)
}

/// The nested index of the cell that holds the 1-based HPX12 grid position
/// `(x, y)` at `order`, or `i64::MAX` for a bad position or one that is not
/// on the sky (moc.c `PosToNested`).
///
/// The cell used is the one with the nearest center.
/// A position on the edge of the sky, such as one on a meridian that divides
/// two polar facets, is on the edge of a cell, and the nearest center can
/// then be that of a cell that is off the sky.
/// If so, the cell on the other side of the edge is used.
/// A position within the margin the HPX projection allows for rounding of an
/// edge is treated as being on it.
fn pos_to_nested(order: i32, x: f64, y: f64) -> i64 {
    if x == BAD_VALUE || y == BAD_VALUE {
        return i64::MAX;
    }
    // C: five facets along each axis; a pixel step is 45 degrees over the
    // pixels along a facet edge.
    let size = 5.0 * f64::from(1_i32 << order);
    let tol = HPXTOL * f64::from(1_i32 << order) / 45.0;
    // C: the nearest cell, plus the cell across the edge if on one.
    let candidates = |v: f64| {
        let mut c = [v.round(), 0.0];
        let mut n = 1;
        let edge = v.floor() + 0.5;
        if (v - edge).abs() <= tol {
            c[1] = if c[0] > edge { edge - 0.5 } else { edge + 0.5 };
            n = 2;
        }
        (c, n)
    };
    let (ix, nx) = candidates(x);
    let (iy, ny) = candidates(y);
    for &jy in &iy[..ny] {
        for &jx in &ix[..nx] {
            if (1.0..=size).contains(&jx) && (1.0..=size).contains(&jy) {
                let result = xy_to_nested(order, jx as i32, jy as i32);
                if result != i64::MAX {
                    return result;
                }
            }
        }
    }
    i64::MAX
}

/// The Mapping from ICRS (RA, Dec) to 1-based grid coordinates in an HPX12
/// projection of the whole sky at `order`, in which each pixel is one
/// HEALPix cell (moc.c `GetHPX12FrameSet`, inverted as `GetCachedMapping`
/// takes it from the FrameSet).
fn hpx12_mapping(order: i32) -> AstResult<DynMapping> {
    let mut map = hpx12_grid_to_icrs(order)?;
    map.invert();
    Ok(Box::new(map))
}

/// The Mapping from HPX12 grid coordinates at `order` to ICRS, as moc.c
/// `GetHPX12FrameSet` builds it.
fn hpx12_grid_to_icrs(order: i32) -> AstResult<CmpMap> {
    let nppf = f64::from(1_i32 << order);
    let s = -0.5 * (1.0 + 5.0 * nppf);
    let sm1 = ShiftMap::new(vec![s, s])?;
    let m = DPI / (4.0 * nppf);
    let mm = MatrixMap::new(ndarray::array![[m, m], [-m, m]])?;
    let mut wm = WcsMap::new(2, WcsProjection::Hpx, 1, 2)?;
    wm.set_pv(1, 3, 180.0)?;
    wm.set_lon_check(false);
    wm.invert();
    let sm2 = ShiftMap::new(vec![DPI, 0.0])?;
    let map1 = CmpMap::new(Box::new(sm1), Box::new(mm), Composition::Series)?;
    let map2 = CmpMap::new(Box::new(map1), Box::new(wm), Composition::Series)?;
    CmpMap::new(Box::new(map2), Box::new(sm2), Composition::Series)
}

/// A value derived from a Moc's ranges and MaxOrder, kept until they change
/// (moc.c `ClearCache`).
#[derive(Debug, Default)]
struct MocCache {
    /// The normalized form (moc.c `inorm` or `knorm`) and whether it uses 4
    /// byte values.
    norm: Option<(Vec<i64>, bool)>,
    /// The boundary mesh in ICRS, and with it the mesh indices in order
    /// round each perimeter (moc.c `meshdist`), a negative index starting
    /// another perimeter.
    basemesh: Option<(Vec<Vec<f64>>, Vec<i32>)>,
    /// The bounding box in ICRS.
    bounds: Option<([f64; 2], [f64; 2])>,
    /// The area, in square arc-minutes.
    area: Option<f64>,
    /// The default uncertainty.
    unc: Option<DynRegion>,
    /// The ICRS to HPX12 grid Mapping at each order, which depends only on
    /// the order and so survives a cleared cache.
    maps: Vec<Option<DynMapping>>,
}

impl Clone for MocCache {
    /// moc.c `Copy`: the derived values are copied and the Mappings are not.
    fn clone(&self) -> Self {
        MocCache {
            norm: self.norm.clone(),
            basemesh: self.basemesh.clone(),
            bounds: self.bounds,
            area: self.area,
            unc: self.unc.as_ref().map(|u| u.clone_region()),
            maps: Vec::new(),
        }
    }
}

/// An arbitrary region of the sky made of HEALPix cells.
///
/// A Moc describes a region of the sky as the IVOA MOC (Multi-Order
/// Coverage) recommendation does
/// (<http://www.ivoa.net/documents/MOC/>): a collection of cells from the
/// HEALPix tessellation of the sky.
/// It can describe any area, provided its edges follow the edges of the
/// cells.
/// Other Regions describe exact geometric shapes in any coordinate system;
/// a Moc describes a set of cells on the sky.
///
/// A MOC always describes its area in ICRS.
/// Like any Region, a Moc can be given another celestial coordinate system
/// by setting a Frame attribute such as System through it; while it is
/// [Adaptive](Region::is_adaptive) it then describes the same area in the
/// new system.
///
/// A Moc is made empty, describing no area of the sky, by [`Moc::new`].
/// Areas are then combined with it by
/// [`add_region`](Self::add_region), [`add_pixel_mask`](Self::add_pixel_mask),
/// [`add_cell`](Self::add_cell), [`add_moc_data`](Self::add_moc_data) and
/// [`add_moc_string`](Self::add_moc_string), each taking a [`CmpOperator`]
/// saying whether to keep the intersection, the union or the exclusive
/// disjunction.
/// [`test_cell`](Self::test_cell) and [`get_cell`](Self::get_cell) look at
/// single cells.
/// For a FITS binary table, [`get_moc_data`](Self::get_moc_data) gives the
/// values and [`get_moc_header`](Self::get_moc_header) the headers;
/// [`get_moc_string`](Self::get_moc_string) gives the string or JSON form
/// of the recommendation.
///
/// The attributes are [MaxOrder](Self::max_order), [MaxRes](Self::max_res),
/// [MinOrder](Self::min_order), [MinRes](Self::min_res),
/// [MocArea](Self::moc_area), [MocLength](Self::moc_length) and
/// [MocType](Self::moc_type).
/// MaxOrder fixes the resolution of the Moc: every cell is held at that
/// order, a cell added at a lower order being held as the cells at
/// MaxOrder that it contains.
///
/// A Moc has no defining points, so
/// [`region_points`](Region::region_points) returns none.
/// Its default uncertainty is a [`Circle`](super::Circle) whose radius is
/// the size of a cell at MaxOrder.
/// It is always [bounded](Region::is_bounded), since it lies on the sky.
/// [Closed](Self::is_closed) and [MeshSize](Self::mesh_size) work as their
/// documentation here describes.
///
/// The number of cells in the normalized Moc, [MocLength](Self::moc_length),
/// must fit in an `i32`.
///
/// # Examples
///
/// ```
/// use starlink_ast::regions::{CmpOperator, Moc, Region};
///
/// let mut moc = Moc::new();
/// moc.add_cell(CmpOperator::Or, 3, 100)?;
/// assert_eq!(moc.max_order(), 3);
/// assert!(moc.test_cell(3, 100, false)?);
/// assert!(!moc.test_cell(3, 101, false)?);
/// assert_eq!(moc.get_moc_string(false)?, "3/100");
/// assert!(moc.is_bounded()?);
/// # Ok::<(), starlink_ast::error::AstError>(())
/// ```
#[derive(Debug, Clone)]
pub struct Moc {
    pub(crate) data: RegionData,
    /// The HEALPix order of the ranges (C's `maxorder`), when set.
    pub(crate) max_order: Option<i32>,
    /// The order at which to search when adding a Region (C's `minorder`),
    /// when set.
    pub(crate) min_order: Option<i32>,
    /// The ranges of nested indices at MaxOrder, `(low, high)` pairs in
    /// increasing order (C's `range`).
    pub(crate) range: Vec<i64>,
    cache: RefCell<MocCache>,
}

impl Default for Moc {
    fn default() -> Self {
        Self::new()
    }
}

impl Moc {
    /// An empty Moc, describing no area of the sky.
    ///
    /// Its Frame is an ICRS [`SkyFrame`], and none of its attributes is set.
    /// Set [MaxOrder](Self::max_order) before adding the first area if the
    /// value that area would give it is not wanted.
    #[doc(alias = "astMoc")]
    pub fn new() -> Self {
        let frame: DynFrame = Box::new(SkyFrame::new(SkySystem::Icrs));
        Moc {
            data: RegionData::new(frame, Vec::new()),
            max_order: None,
            min_order: None,
            range: Vec::new(),
            cache: RefCell::new(MocCache::default()),
        }
    }

    /// A Moc from the parts a dump gives.
    pub(crate) fn from_parts(
        data: RegionData,
        max_order: Option<i32>,
        min_order: Option<i32>,
        range: Vec<i64>,
    ) -> Self {
        Moc {
            data,
            max_order,
            min_order,
            range,
            cache: RefCell::new(MocCache::default()),
        }
    }

    /// Make a change to the Frame this Moc represents, keeping the Moc
    /// consistent with it.
    ///
    /// `f` is applied as a Frame attribute set through the Moc is.
    /// While the Moc is [Adaptive](Region::is_adaptive), the change is made
    /// to the Frame it represents, and the Moc is remapped into the new
    /// coordinate system so that it covers the same area.
    /// Otherwise the change is made to both the Frame it represents and the
    /// Frame it was defined in.
    /// `f` makes the change to each Frame it is made to, so it may be called
    /// more than once.
    ///
    /// # Errors
    ///
    /// Passes on the error returned by `f`, and the error of remapping the
    /// Moc.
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

    /// The number of ranges.
    fn nrange(&self) -> usize {
        self.range.len() / 2
    }

    /// moc.c `ClearCache`.
    fn clear_cache(&self) {
        let mut cache = self.cache.borrow_mut();
        cache.norm = None;
        cache.basemesh = None;
        cache.bounds = None;
        cache.area = None;
        cache.unc = None;
        self.data.invalidate_cache();
    }

    // ------------------------------------------------------------------
    // Attributes
    // ------------------------------------------------------------------

    /// The MaxOrder attribute: the HEALPix order of the Moc's cells, which
    /// fixes its best resolution.
    ///
    /// It lies in the range 0 to [`MOC_MAX_ORDER`].
    /// Each order halves the size of the cells of the order below it: order
    /// 18 gives a resolution of about 0.8 arc-seconds, and 19 about 0.4.
    /// [MaxRes](Self::max_res) gives the same resolution in arc-seconds.
    ///
    /// It can be set only once: once set, it cannot be set again or
    /// cleared.
    /// If it has not been set when the first area is added to the Moc, the
    /// method adding the area sets it:
    ///
    /// - [`add_cell`](Self::add_cell): the order of the cell.
    /// - [`add_region`](Self::add_region): for a Moc, its MaxOrder;
    ///   otherwise the order whose cells are closest in size to 0.1% of the
    ///   radius of the Region's bounding disc
    ///   ([`get_region_disc`](Region::get_region_disc)).
    /// - [`add_pixel_mask`](Self::add_pixel_mask): an order whose cells are
    ///   no larger than half the size of the pixel at the center of the
    ///   array.
    /// - [`add_moc_data`](Self::add_moc_data) and
    ///   [`add_moc_string`](Self::add_moc_string): their `maxorder`
    ///   argument, or, if that is negative, the highest order in the MOC
    ///   they are given.
    ///
    /// Default: -1, until it is set.
    #[doc(alias = "MaxOrder")]
    pub fn max_order(&self) -> i32 {
        self.max_order.unwrap_or(-1)
    }

    /// Whether [MaxOrder](Self::max_order) has been set, which also tells
    /// whether [MaxRes](Self::max_res) has.
    pub fn test_max_order(&self) -> bool {
        self.max_order.is_some()
    }

    /// Set [MaxOrder](Self::max_order).
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Nowrt`] if MaxOrder is already set.
    /// - [`ErrorCode::Invar`] if `value` is outside the range 0 to
    ///   [`MOC_MAX_ORDER`].
    pub fn set_max_order(&mut self, value: i32) -> AstResult<()> {
        if self.test_max_order() {
            return Err(self.max_order_fixed(&format!("MaxOrder={value}"), "MaxOrder"));
        }
        self.store_max_order(value)
    }

    /// Clear [MaxOrder](Self::max_order) and so [MaxRes](Self::max_res).
    ///
    /// Since MaxOrder cannot be cleared once set, this succeeds only while it
    /// is not set, when it changes nothing.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Nowrt`] if MaxOrder is set.
    pub fn clear_max_order(&mut self) -> AstResult<()> {
        if self.test_max_order() {
            return Err(AstError::new(
                ErrorCode::Nowrt,
                "astClear: Invalid attempt to clear the \"maxorder\" value for a Moc.",
            )
            .with_context("The previously set value cannot be changed."));
        }
        self.max_order = None;
        self.clear_cache();
        Ok(())
    }

    /// The MaxRes attribute: the best resolution of the Moc, in
    /// arc-seconds, the mean size of a cell at [MaxOrder](Self::max_order).
    ///
    /// It is MaxOrder expressed in arc-seconds, and like MaxOrder it can be
    /// set only once.
    /// [`test_max_order`](Self::test_max_order) and
    /// [`clear_max_order`](Self::clear_max_order) test and clear it.
    ///
    /// Default: 0, until MaxOrder is set.
    #[doc(alias = "MaxRes")]
    pub fn max_res(&self) -> f64 {
        if self.test_max_order() {
            order_to_res(self.max_order())
        } else {
            0.0
        }
    }

    /// Set [MaxRes](Self::max_res): [MaxOrder](Self::max_order) becomes the
    /// order whose cells are closest to `res` arc-seconds in size.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Nowrt`] if MaxOrder is already set.
    /// - [`ErrorCode::Invar`] if that order is outside the range 0 to
    ///   [`MOC_MAX_ORDER`].
    pub fn set_max_res(&mut self, res: f64) -> AstResult<()> {
        if self.test_max_order() {
            return Err(self.max_order_fixed(&format!("MaxRes={res}"), "MaxRes"));
        }
        self.store_max_order(res_to_order(res))
    }

    /// The error `astSet` reports for a MaxOrder or MaxRes setting once
    /// MaxOrder is set.
    fn max_order_fixed(&self, setting: &str, name: &str) -> AstError {
        AstError::new(
            ErrorCode::Nowrt,
            format!("astSet: The setting \"{setting}\" is invalid for a Moc."),
        )
        .with_context(format!(
            "The previously set \"{name}\" value cannot be changed."
        ))
    }

    /// moc.c `SetMaxOrder`, which `astSet` and the methods that add cells
    /// use.
    pub(crate) fn store_max_order(&mut self, value: i32) -> AstResult<()> {
        if !(0..=MOC_MAX_ORDER).contains(&value) {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "astSetMaxOrder(Moc): Invalid value ({value}) supplied for parameter \
                     'MaxOrder'."
                ),
            ));
        }
        self.max_order = Some(value);
        self.clear_cache();
        Ok(())
    }

    /// The MinOrder attribute: the HEALPix order at which
    /// [`add_region`](Self::add_region) and
    /// [`add_pixel_mask`](Self::add_pixel_mask) start their search.
    ///
    /// It is the order of the initial grid of cells those methods use to
    /// find the parts of the sky inside or outside the Region or pixel
    /// mask, in the range 0 to [`MOC_MAX_ORDER`].
    ///
    /// For [`add_region`](Self::add_region) it changes only the time taken:
    /// the search finds the cells at MaxOrder whose centers are inside the
    /// Region whatever the value of MinOrder, and is fastest when MinOrder
    /// is a few orders below MaxOrder.
    /// A value at or above MaxOrder tests every cell of the bounding box at
    /// its center, which is slow.
    /// The exception is a Region whose boundary cannot be traced by a mesh
    /// (a [`NullRegion`](crate::regions::NullRegion), an
    /// [`Interval`](crate::regions::Interval) unbounded on an axis, or any
    /// Region whose boundary mesh has a bad point), which is searched as a
    /// pixel mask is.
    ///
    /// For [`add_pixel_mask`](Self::add_pixel_mask) it sets the size of the
    /// largest hole or island that may be missed: a hole in the selected
    /// area, or an island of it, smaller than one cell at this order may be
    /// filled in or left out.
    /// For instance, with MaxOrder 16 (a resolution of 3.2 arc-seconds) the
    /// default MinOrder is 11, so holes smaller than about 100 arc-seconds
    /// may be filled in.
    /// A higher value misses smaller features but takes longer; to miss no
    /// pixels, set MinOrder to MaxOrder or a little higher.
    /// [MinRes](Self::min_res) gives the same resolution in arc-seconds.
    ///
    /// If MinOrder has not been set, [`add_region`](Self::add_region) and
    /// [`add_pixel_mask`](Self::add_pixel_mask) start at a lower order than
    /// the default if the bounding box of the Region or pixel array would
    /// hold more than about 260000 cells at the default order, so that the
    /// time and memory they need are bounded.
    /// The value of MinOrder itself is not changed.
    /// Set MinOrder to use a particular order whatever the size of the
    /// Region or pixel array.
    ///
    /// Default: [MaxOrder](Self::max_order) minus 5, but not less than 0.
    #[doc(alias = "MinOrder")]
    pub fn min_order(&self) -> i32 {
        self.min_order
            .unwrap_or_else(|| (self.max_order() - 5).max(0))
    }

    /// Whether [MinOrder](Self::min_order) has been set, which also tells
    /// whether [MinRes](Self::min_res) has.
    pub fn test_min_order(&self) -> bool {
        self.min_order.is_some()
    }

    /// Set [MinOrder](Self::min_order); a value outside the range 0 to
    /// [`MOC_MAX_ORDER`] is stored as the nearer end of the range.
    pub fn set_min_order(&mut self, value: i32) {
        self.min_order = Some(value.clamp(0, MOC_MAX_ORDER));
    }

    /// Clear [MinOrder](Self::min_order), reverting to its default; this
    /// also clears [MinRes](Self::min_res).
    pub fn clear_min_order(&mut self) {
        self.min_order = None;
    }

    /// The MinRes attribute: the resolution, in arc-seconds, at which
    /// [`add_region`](Self::add_region) and
    /// [`add_pixel_mask`](Self::add_pixel_mask) start their search.
    ///
    /// It is [MinOrder](Self::min_order) expressed in arc-seconds: the mean
    /// size of a cell at that order, which for a pixel mask is the size of
    /// the largest hole or island that may be missed.
    /// [`test_min_order`](Self::test_min_order) and
    /// [`clear_min_order`](Self::clear_min_order) test and clear it.
    ///
    /// Default: the resolution of the default MinOrder.
    #[doc(alias = "MinRes")]
    pub fn min_res(&self) -> f64 {
        order_to_res(self.min_order())
    }

    /// Set [MinRes](Self::min_res): [MinOrder](Self::min_order) becomes the
    /// order whose cells are closest to `res` arc-seconds in size.
    pub fn set_min_res(&mut self, res: f64) {
        self.set_min_order(res_to_order(res));
    }

    /// The MocArea attribute: the area the Moc covers, in square
    /// arc-minutes.
    ///
    /// It is the number of cells at [MaxOrder](Self::max_order) times the
    /// mean area of a cell.
    /// It is read-only.
    #[doc(alias = "MocArea")]
    pub fn moc_area(&self) -> f64 {
        if let Some(area) = self.cache.borrow().area {
            return area;
        }
        let count: i64 = self.range.chunks(2).map(|r| r[1] - r[0] + 1).sum();
        let res = order_to_res(self.max_order()) / 60.0;
        let area = res * res * count as f64;
        self.cache.borrow_mut().area = Some(area);
        area
    }

    /// The MocLength attribute: the number of cells in the normalized Moc,
    /// which is the number of rows needed to describe it in a FITS binary
    /// table.
    ///
    /// The normalized Moc, as the MOC recommendation defines it, holds each
    /// area in the largest cells that fit it, so its cells have a mix of
    /// orders.
    /// It is read-only.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Bgmoc`] if the normalized Moc has too many cells to
    /// count in an `i32`.
    #[doc(alias = "MocLength")]
    pub fn moc_length(&self) -> AstResult<usize> {
        self.with_norm("astGetMocLength", |norm, _| norm.len())
    }

    /// The MocType attribute: the number of bytes, 4 or 8, in each value
    /// needed to describe the Moc in a FITS binary table.
    ///
    /// The table has a single column of signed integers of this size.
    /// It is 4 while [MaxOrder](Self::max_order) is below 14, except for a
    /// Moc with no cells, for which it is 8.
    /// It is read-only.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Bgmoc`] as for [`moc_length`](Self::moc_length).
    #[doc(alias = "MocType")]
    pub fn moc_type(&self) -> AstResult<i32> {
        self.with_norm("astGetMocType", |norm, is32| {
            if is32 && !norm.is_empty() { 4 } else { 8 }
        })
    }

    /// Run `f` on the normalized form, making it first if needed (moc.c
    /// `GetNorm`): the NUNIQ value of every cell of the MOC, the cells at
    /// each order being those whole cells the ranges hold that a lower order
    /// did not take. The values are 4 byte ones below order 14.
    fn with_norm<T>(&self, method: &str, f: impl FnOnce(&[i64], bool) -> T) -> AstResult<T> {
        if self.cache.borrow().norm.is_none() {
            let maxorder = self.max_order();
            let mut ranges: Vec<i64> = self.range.clone();
            let mut norm: Vec<i64> = Vec::new();
            let mut order = 0;
            while order <= maxorder && !ranges.is_empty() {
                let nuniq_offset = 1_i64 << (2 * (order + 1));
                let shift = 2 * (maxorder - order);
                let offset = (1_i64 << shift) - 1;
                let mut newranges = Vec::new();
                for r in ranges.chunks(2) {
                    let (min, max) = (r[0], r[1]);
                    let mut m1 = (min + offset) >> shift;
                    let mut m2 = (max + 1) >> shift;
                    if m2 > m1 {
                        if (i32::MAX as i64) - (norm.len() as i64) < m2 - m1 + 2 {
                            return Err(AstError::new(
                                ErrorCode::Bgmoc,
                                format!("{method}(Moc): The normalised MOC has too many elements."),
                            ));
                        }
                        norm.extend((m1..m2).map(|npix| nuniq_offset + npix));
                        m1 <<= shift;
                        m2 = (m2 << shift) - 1;
                        if m1 <= min {
                            if m2 < max {
                                newranges.extend([m2 + 1, max]);
                            }
                        } else if m2 >= max {
                            newranges.extend([min, m1 - 1]);
                        } else {
                            newranges.extend([min, m1 - 1, m2 + 1, max]);
                        }
                    } else {
                        newranges.extend([min, max]);
                    }
                }
                ranges = newranges;
                order += 1;
            }
            self.cache.borrow_mut().norm = Some((norm, maxorder < 14));
        }
        let cache = self.cache.borrow();
        let (norm, is32) = cache.norm.as_ref().expect("normalised form made above");
        Ok(f(norm, *is32))
    }

    // ------------------------------------------------------------------
    // Cells
    // ------------------------------------------------------------------

    /// Combine a single HEALPix cell with the Moc.
    ///
    /// The cell is the one at HEALPix `order` with nested index `npix`, as
    /// the MOC recommendation numbers them.
    /// `cmode` says how it is combined:
    ///
    /// - [`CmpOperator::And`]: the cell is removed, if the Moc includes it.
    /// - [`CmpOperator::Or`]: the cell is added, if the Moc does not include
    ///   it.
    /// - [`CmpOperator::Xor`]: the cell is toggled, removed if the Moc
    ///   includes it and added if not.
    ///
    /// If [MaxOrder](Self::max_order) is not set, it is set to `order`, so
    /// the cells of the highest order should usually be added first.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Invar`] if `order` is outside the range 0 to
    /// [`MOC_MAX_ORDER`] or above MaxOrder, or `npix` is negative or beyond
    /// the last cell at `order`.
    #[doc(alias = "astAddCell")]
    pub fn add_cell(&mut self, cmode: CmpOperator, order: i32, npix: i64) -> AstResult<()> {
        if !(0..=MOC_MAX_ORDER).contains(&order) {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "astAddCell(Moc): Invalid value ({order}) supplied for parameter 'order' - \
                     must be no greater than {MOC_MAX_ORDER}."
                ),
            ));
        }
        if npix < 0 || npix > max_npix(order) {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "astAddCell(Moc): Invalid value ({npix}) supplied for parameter 'npix' - \
                     must be greater than 0 and less than {}.",
                    max_npix(order) + 1
                ),
            ));
        }
        let maxorder = if self.test_max_order() {
            let maxorder = self.max_order();
            if maxorder < order {
                return Err(AstError::new(
                    ErrorCode::Invar,
                    format!(
                        "astAddCell(Moc): Invalid value ({order}) supplied for parameter \
                         'order' - must be no greater than the Moc's MaxOrder attribute \
                         ({maxorder})."
                    ),
                ));
            }
            maxorder
        } else {
            self.store_max_order(order)?;
            order
        };
        let shift = 2 * (maxorder - order);
        let irange = self.nrange();
        self.range
            .extend([npix << shift, ((npix + 1) << shift) - 1]);
        self.moc_norm(
            cmode == CmpOperator::And,
            cmode,
            irange,
            maxorder,
            "astAddCell",
        )
    }

    /// moc.c `astMocNorm`: sort and merge ranges `nold` onwards, replace them
    /// with the gaps between them if `negate`, and combine them with the
    /// earlier ranges by `cmode`.
    pub(crate) fn moc_norm(
        &mut self,
        negate: bool,
        cmode: CmpOperator,
        nold: usize,
        maxorder: i32,
        method: &str,
    ) -> AstResult<()> {
        self.merge_ranges(nold);
        if negate {
            self.negate_ranges(nold, maxorder);
        }
        self.combine_ranges(cmode, method)
    }

    /// moc.c `MergeRanges`: sort ranges `start` onwards by their lower bound
    /// and merge those that touch or overlap.
    fn merge_ranges(&mut self, start: usize) {
        let nrange = self.nrange();
        if nrange > 1 && start + 1 < nrange {
            let mut pairs: Vec<[i64; 2]> = self.range[2 * start..]
                .chunks(2)
                .map(|r| [r[0], r[1]])
                .collect();
            pairs.sort_by_key(|p| p[0]);
            let mut merged: Vec<[i64; 2]> = vec![pairs[0]];
            for p in &pairs[1..] {
                let last = merged.last_mut().expect("merged starts non-empty");
                if p[0] <= last[1] + 1 {
                    if p[1] > last[1] {
                        last[1] = p[1];
                    }
                } else {
                    merged.push(*p);
                }
            }
            self.range.truncate(2 * start);
            self.range.extend(merged.iter().flatten());
        }
        self.clear_cache();
    }

    /// moc.c `NegateRanges`: replace ranges `start` onwards with the gaps
    /// between them, at `order`.
    fn negate_ranges(&mut self, start: usize, order: i32) {
        let nrange = self.nrange();
        if nrange == 0 || start >= nrange {
            return;
        }
        let max_nest = 12 * (1_i64 << (2 * order));
        let r = &mut self.range;
        if r[2 * start] == 0 {
            let mut irange = start;
            while irange < nrange {
                let p = 2 * irange;
                if r[p + 1] >= max_nest - 1 {
                    break;
                } else if irange < nrange - 1 {
                    r[p] = r[p + 1] + 1;
                    r[p + 1] = r[p + 2] - 1;
                } else {
                    r[p] = r[p + 1] + 1;
                    r[p + 1] = max_nest - 1;
                }
                irange += 1;
            }
            r.truncate(2 * irange);
        } else {
            let mut istart = 0;
            for irange in start..nrange {
                let p = 2 * irange;
                let next_start = r[p + 1] + 1;
                r[p + 1] = r[p] - 1;
                r[p] = istart;
                istart = next_start;
            }
            if istart < max_nest {
                r.extend([istart, max_nest - 1]);
            }
        }
    }

    /// moc.c `CombineRanges`: combine all the ranges, the end points of each
    /// sorted together, by union (OR), intersection (AND) or exclusive
    /// disjunction (XOR), and merge adjacent results.
    fn combine_ranges(&mut self, cmode: CmpOperator, method: &str) -> AstResult<()> {
        let _ = method;
        let inter = |message: String| AstError::new(ErrorCode::Inter, message);
        if self.nrange() > 1 {
            // (value, is the start of a range), starts sorting before ends
            // at the same value.
            let mut list: Vec<(i64, bool)> = self
                .range
                .iter()
                .enumerate()
                .map(|(i, &v)| (v, i % 2 == 0))
                .collect();
            list.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));

            let mut new: Vec<i64> = Vec::new();
            let mut depth = 0_i32;
            match cmode {
                CmpOperator::Or => {
                    for &(value, start) in &list {
                        if start {
                            if depth == 0 {
                                new.push(value);
                            }
                            depth += 1;
                        } else {
                            depth -= 1;
                            if depth == 0 {
                                new.push(value);
                            } else if depth < 0 {
                                return Err(inter(format!(
                                    "CombineRanges(Moc): Negative depth at end-point {value} \
                                     (internal programming error)."
                                )));
                            }
                        }
                    }
                }
                CmpOperator::And => {
                    for &(value, start) in &list {
                        depth += if start { 1 } else { -1 };
                        if depth > 2 {
                            return Err(inter(format!(
                                "CombineRanges(Moc): More than 2 active ranges at {value} \
                                 (internal programming error)."
                            )));
                        } else if depth == 2 {
                            new.extend([value, 0]);
                        } else if depth == 1 && !start {
                            let n = new.len();
                            new[n - 1] = value;
                        } else if depth < 0 {
                            return Err(inter(format!(
                                "CombineRanges(Moc): Negative depth at {value} (internal \
                                 programming error)."
                            )));
                        }
                    }
                }
                CmpOperator::Xor => {
                    // C keeps a pointer to the current range, which a
                    // dropped range leaves in place for the next to overwrite.
                    let mut nnew = 0_usize;
                    let mut cur = 0_usize;
                    for &(value, start) in &list {
                        depth += if start { 1 } else { -1 };
                        if depth > 2 {
                            return Err(inter(format!(
                                "CombineRanges(Moc): More than 2 active ranges at {value} \
                                 (internal programming error)."
                            )));
                        } else if depth == 2 {
                            new[cur + 1] = value - 1;
                            if new[cur + 1] < new[cur] {
                                nnew -= 1;
                            }
                        } else if depth == 1 {
                            new.resize(2 * (nnew + 1), 0);
                            cur = 2 * nnew;
                            new[cur] = value + i64::from(!start);
                            nnew += 1;
                        } else if depth < 0 {
                            return Err(inter(format!(
                                "CombineRanges(Moc): Negative depth at {value} (internal \
                                 programming error)."
                            )));
                        } else {
                            new[cur + 1] = value;
                            if new[cur + 1] < new[cur] {
                                nnew -= 1;
                            }
                        }
                    }
                    new.truncate(2 * nnew);
                }
            }
            if depth != 0 {
                return Err(inter(format!(
                    "CombineRanges(Moc): Un-balanced ranges - final depth {depth} (internal \
                     programming error)."
                )));
            }
            self.range = new;

            // Check the ranges, and merge adjacent ones.
            if !self.range.is_empty() {
                let r = &self.range;
                if r[1] < r[0] {
                    return Err(inter(format!(
                        "CombineRanges(Moc): Range 0 [{}:{}] - upper bound lower than lower \
                         bound (internal programming error).",
                        r[0], r[1]
                    )));
                }
                let mut merged: Vec<i64> = vec![r[0], r[1]];
                for irange in 1..self.nrange() {
                    let (lo, hi) = (r[2 * irange], r[2 * irange + 1]);
                    let (plo, phi) = (r[2 * irange - 2], r[2 * irange - 1]);
                    if hi < lo {
                        return Err(inter(format!(
                            "CombineRanges(Moc): Range {irange} [{lo}:{hi}] - upper bound \
                             lower than lower bound (internal programming error)."
                        )));
                    } else if phi >= lo {
                        return Err(inter(format!(
                            "CombineRanges(Moc): Range {} [{plo}:{phi}] overlaps range \
                             {irange} [{lo}:{hi}] (internal programming error).",
                            irange - 1
                        )));
                    } else if phi == lo - 1 {
                        let n = merged.len();
                        merged[n - 1] = hi;
                    } else {
                        merged.extend([lo, hi]);
                    }
                }
                self.range = merged;
            }
        }
        self.clear_cache();
        Ok(())
    }

    /// Whether the Moc includes a single HEALPix cell.
    ///
    /// The cell is the one at HEALPix `order` with nested index `npix`.
    /// A cell at an order above [MaxOrder](Self::max_order) is never
    /// included, and nor is any cell while MaxOrder is not set.
    /// `parent` decides the result for a cell that the Moc includes only as
    /// part of its parent cell, at the order below, which the Moc includes
    /// whole: true if `parent` is, and false otherwise.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Invar`] if `order` is outside the range 0 to
    /// [`MOC_MAX_ORDER`], or `npix` is negative or beyond the last cell at
    /// `order`.
    #[doc(alias = "astTestCell")]
    pub fn test_cell(&self, order: i32, npix: i64, parent: bool) -> AstResult<bool> {
        if !(0..=MOC_MAX_ORDER).contains(&order) {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "astTestCell(Moc): Invalid value ({order}) supplied for parameter 'order' \
                     - must be no greater than {MOC_MAX_ORDER}."
                ),
            ));
        }
        if npix < 0 || npix > max_npix(order) {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "astTestCell(Moc): Invalid value ({npix}) supplied for parameter 'npix' - \
                     must be greater than 0 and less than {}.",
                    max_npix(order) + 1
                ),
            ));
        }
        let maxorder = self.max_order();
        if order > maxorder {
            return Ok(false);
        }
        let covers = |shift: i32, npix: i64| {
            let ilow = npix << shift;
            let ihigh = ((npix + 1) << shift) - 1;
            self.range.chunks(2).any(|r| r[0] <= ilow && r[1] >= ihigh)
        };
        let shift = 2 * (maxorder - order);
        let mut result = covers(shift, npix);
        if result && !parent && covers(shift + 2, npix >> 2) {
            result = false;
        }
        Ok(result)
    }

    /// The HEALPix order and nested index of a cell of the normalized Moc.
    ///
    /// `icell` counts the cells of the normalized Moc, as
    /// [`moc_length`](Self::moc_length) describes it, from zero, in the
    /// order of the MOC recommendation: by order, then by index.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Invar`] if `icell` is negative, or not less than
    ///   [MocLength](Self::moc_length).
    /// - [`ErrorCode::Bgmoc`] as for [`moc_length`](Self::moc_length).
    #[doc(alias = "astGetCell")]
    pub fn get_cell(&self, icell: i32) -> AstResult<(i32, i64)> {
        let moclen = self.moc_length()? as i32;
        if icell < 0 {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "astGetCell(Moc): Invalid value ({icell} zero-based) supplied for parameter \
                     'icell' - must be greater than or equal to zero."
                ),
            ));
        }
        if icell >= moclen {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "astGetCell(Moc): Invalid value ({icell} zero-based) supplied for parameter \
                     'icell' - must be less than {moclen}."
                ),
            ));
        }
        self.with_norm("astGetCell", |norm, _| decode_nuniq(norm[icell as usize]))
    }

    /// The sky boundary of the HEALPix cell `npix` at `order`, as ICRS
    /// positions in radians.
    ///
    /// The result has `4 * points_per_edge` entries of `[ra, dec]`, with RA
    /// in `[0, 2π)`.
    /// Entry `k * points_per_edge` is corner `k` of the cell, and the entries
    /// after it are the points at fractions `j / points_per_edge`, `j` in
    /// `1..points_per_edge`, of the straight segment in the HPX grid from
    /// corner `k` to corner `k + 1`, the last edge returning to corner 0.
    /// The corners are the cell's west, north, east and south vertices, in
    /// that order.
    /// The corners lie a hundred-thousandth of a cell inside the true cell
    /// corners, as those of the boundary mesh do.
    /// The cell need not belong to the Moc.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Invar`] if `order` is outside the range 0 to
    ///   [`MOC_MAX_ORDER`], `npix` is negative or beyond the last cell at
    ///   `order`, or `points_per_edge` is zero.
    /// - [`ErrorCode::Inter`] if a point has no sky position.
    // Takes its corners from `grid_corners`, as `make_corners` does, and mirrors its RA
    // normalization.
    pub fn cell_boundary(
        &self,
        order: i32,
        npix: i64,
        points_per_edge: usize,
    ) -> AstResult<Vec<[f64; 2]>> {
        if !(0..=MOC_MAX_ORDER).contains(&order) {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "cell_boundary(Moc): Invalid value ({order}) supplied for parameter \
                     'order' - must be in the range 0 to {MOC_MAX_ORDER}."
                ),
            ));
        }
        if npix < 0 || npix > max_npix(order) {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "cell_boundary(Moc): Invalid value ({npix}) supplied for parameter 'npix' - \
                     must be in the range 0 to {}.",
                    max_npix(order)
                ),
            ));
        }
        if points_per_edge == 0 {
            return Err(AstError::new(
                ErrorCode::Invar,
                "cell_boundary(Moc): Invalid value (0) supplied for parameter \
                 'points_per_edge' - must be at least 1.",
            ));
        }
        let (ix, iy) = nested_to_xy(npix, order);
        let (ix, iy) = (f64::from(ix), f64::from(iy));
        let corners = grid_corners(ix, iy);
        let n = points_per_edge;
        let mut grid = PointSet::zeros(4 * n, 2);
        for k in 0..4 {
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            for j in 0..n {
                let f = j as f64 / n as f64;
                let mut p = grid.point_mut(k * n + j);
                p[0] = a[0] + f * (b[0] - a[0]);
                p[1] = a[1] + f * (b[1] - a[1]);
            }
        }
        let sky = self.cached_mapping(order)?.transform(&grid, false)?;
        (0..4 * n)
            .map(|i| {
                let p = sky.point(i);
                let (mut ra, dec) = (p[0], p[1]);
                if is_bad(ra) || is_bad(dec) {
                    return Err(AstError::new(
                        ErrorCode::Inter,
                        "cell_boundary(Moc): Bad sky coords at cell boundary point (internal \
                         programming error).",
                    ));
                }
                ra = reduce_turns(ra);
                while ra >= 2.0 * DPI {
                    ra -= 2.0 * DPI;
                }
                while ra < 0.0 {
                    ra += 2.0 * DPI;
                }
                Ok([ra, dec])
            })
            .collect()
    }

    /// The ICRS to HPX12 grid Mapping at `order` (moc.c `GetCachedMapping`).
    fn cached_mapping(&self, order: i32) -> AstResult<DynMapping> {
        let o = order as usize;
        {
            let cache = self.cache.borrow();
            if let Some(Some(map)) = cache.maps.get(o) {
                return Ok(map.clone_box());
            }
        }
        let map = hpx12_mapping(order)?;
        let mut cache = self.cache.borrow_mut();
        if cache.maps.len() <= o {
            cache.maps.resize_with(o + 1, || None);
        }
        cache.maps[o] = Some(map.clone_box());
        Ok(map)
    }
}

/// The order and `npix` a NUNIQ value encodes (the decoding moc.c
/// `GetCell` and `RegBaseMesh` make with a fast log2).
fn decode_nuniq(nuniq: i64) -> (i32, i64) {
    let order = (63 - (nuniq / 4).leading_zeros() as i32) / 2;
    (order, nuniq - (1_i64 << (2 + 2 * order)))
}

// ============================================================================
// The boundary mesh
// ============================================================================

/// A HEALPix cell in the mesh calculation (moc.c `Cell`).
#[derive(Debug, Clone, Copy, Default)]
struct MeshCell {
    corners: [usize; 4],
    ix: i32,
    iy: i32,
    interior: bool,
    isolated: bool,
}

/// A corner position shared by up to four cells (moc.c `Corner`).
#[derive(Debug, Clone, Default)]
struct MeshCorner {
    ra: f64,
    dec: f64,
    cosdec: f64,
    cells: Vec<usize>,
    interior: bool,
    isolated: bool,
    /// The distance round the perimeter, in corners, at which the corner is
    /// reached, negative at the start of each perimeter after the first,
    /// and the distance at which it is reached again where two perimeters
    /// touch; [`UNREACHED`] until then.
    dist: i32,
    dist2: i32,
    /// The index of the corner in the mesh, counting the corners that are
    /// not interior.
    icorner: i32,
    /// The walk's record for stepping back from a dead end: the corner the
    /// perimeter through this one started at, the corner before this one,
    /// the distance before it, and the onward corners already found to go
    /// over the perimeter again.
    path_start: Option<usize>,
    path_backtrack: Option<usize>,
    prev_dist_backtrack: i32,
    path_wrong: [Option<usize>; 4],
}

/// moc.c's `INT_MAX` for a corner the perimeter walk has not reached.
const UNREACHED: i32 = i32::MAX;

/// The positions of a cell's corners in [`MeshCell::corners`].
const BL: usize = 0;
const TL: usize = 1;
const TR: usize = 2;
const BR: usize = 3;

/// An angle with its whole turns removed if it is far out of range, as
/// moc.c does before bringing an angle into range a turn at a time, which
/// for such a value would take a time in proportion to it, or never end if
/// a turn cannot change it (upstream `f38b4a9e`). An infinite value gives
/// NaN, which no loop changes.
fn reduce_turns(angle: f64) -> f64 {
    if angle.abs() > 1.0e6 {
        angle % (2.0 * DPI)
    } else {
        angle
    }
}

/// moc.c `Comp_corner`: Dec first, within `tol`, then RA, within `tol`
/// scaled by the larger cos(Dec) unless `exact`; RA taken in [-PI,PI[ for
/// the second of the two sorts.
fn comp_corner(a: &MeshCorner, b: &MeshCorner, tol: f64, exact: bool, loop_: bool) -> i32 {
    let (mut ra1, mut ra2) = (a.ra, b.ra);
    if loop_ {
        ra1 = reduce_turns(ra1);
        ra2 = reduce_turns(ra2);
        while ra1 < -DPI {
            ra1 += 2.0 * DPI;
        }
        while ra2 < -DPI {
            ra2 += 2.0 * DPI;
        }
        while ra1 >= DPI {
            ra1 -= 2.0 * DPI;
        }
        while ra2 >= DPI {
            ra2 -= 2.0 * DPI;
        }
    }
    let ratol = if exact {
        0.0
    } else if a.cosdec > b.cosdec {
        tol / a.cosdec
    } else {
        tol / b.cosdec
    };
    if (a.dec - b.dec).abs() <= tol {
        if (ra1 - ra2).abs() <= ratol {
            // In an exact sort, corners with the same RA are ordered by Dec,
            // so that the order does not depend on how a sort treats ties.
            if exact && a.dec < b.dec {
                -1
            } else if exact && a.dec > b.dec {
                1
            } else {
                0
            }
        } else if ra1 < ra2 {
            -1
        } else {
            1
        }
    } else if a.dec < b.dec {
        -1
    } else {
        1
    }
}

/// A stable merge sort by a comparison that need not be a total order, as
/// the corner comparison, with its tolerance on Dec, is not.
fn merge_sort_by(v: &mut [usize], cmp: &impl Fn(usize, usize) -> i32) {
    let n = v.len();
    if n < 2 {
        return;
    }
    let mid = n / 2;
    merge_sort_by(&mut v[..mid], cmp);
    merge_sort_by(&mut v[mid..], cmp);
    let mut merged = Vec::with_capacity(n);
    let (mut i, mut j) = (0, mid);
    while i < mid && j < n {
        if cmp(v[j], v[i]) < 0 {
            merged.push(v[j]);
            j += 1;
        } else {
            merged.push(v[i]);
            i += 1;
        }
    }
    merged.extend_from_slice(&v[i..mid]);
    merged.extend_from_slice(&v[j..n]);
    v.copy_from_slice(&merged);
}

/// The cells and corners of one boundary-mesh calculation.
struct Mesh<'a> {
    moc: &'a Moc,
    tol: f64,
    cells: Vec<MeshCell>,
    corners: Vec<MeshCorner>,
}

impl Mesh<'_> {
    /// moc.c `MakeCell`: a new cell, appended to `chain`.
    fn make_cell(&mut self, ix: i32, iy: i32, chain: &mut Vec<usize>) -> usize {
        self.cells.push(MeshCell {
            ix,
            iy,
            ..Default::default()
        });
        let id = self.cells.len() - 1;
        chain.push(id);
        id
    }

    /// moc.c `MakeCorners`: the corners of the cells in `chain`, coincident
    /// ones merged, flagged interior where four cells (or three, at the
    /// eight places three meet) share them, and, if `isolated`, flagged
    /// isolated where they touch only one cell or two diagonally. Returns
    /// the corners in C's chain order, sorted by Dec then RA if `sort`.
    fn make_corners(
        &mut self,
        order: i32,
        chain: &[usize],
        sort: bool,
        isolated: bool,
    ) -> AstResult<Vec<usize>> {
        // C walks a cell chain from its last cell back.
        let cell_order: Vec<usize> = chain.iter().rev().copied().collect();
        let ncell = cell_order.len();
        if ncell > (i32::MAX / 4 - 2) as usize {
            return Err(AstError::new(
                ErrorCode::Bgmoc,
                "astRegBaseMesh(Moc): The normalised MOC has too many elements.",
            ));
        }
        let nppf = 1_i32 << order;
        let (s1, s2, lim) = (nppf + 1, 9 * nppf + 1, nppf);
        let mut grid = PointSet::zeros(4 * ncell, 2);
        let mut cross = false;
        for (icell, &c) in cell_order.iter().enumerate() {
            let (ix, iy) = (f64::from(self.cells[c].ix), f64::from(self.cells[c].iy));
            for (k, corner) in grid_corners(ix, iy).into_iter().enumerate() {
                let mut p = grid.point_mut(4 * icell + k);
                p[0] = corner[0];
                p[1] = corner[1];
            }
            let sxy = self.cells[c].ix + self.cells[c].iy;
            if (sxy - s1).abs() <= lim || (sxy - s2).abs() <= lim {
                cross = true;
            }
        }
        let map = self.moc.cached_mapping(order)?;
        let sky = map.transform(&grid, false)?;

        let base = self.corners.len();
        let mut list: Vec<usize> = Vec::with_capacity(4 * ncell);
        for (icell, &c) in cell_order.iter().enumerate() {
            for k in 0..4 {
                let p = sky.point(4 * icell + k);
                let (mut ra, dec) = (p[0], p[1]);
                if is_bad(ra) || is_bad(dec) {
                    return Err(AstError::new(
                        ErrorCode::Inter,
                        "astRegBaseMesh(Moc): Bad sky coords at corner (internal programming \
                         error).",
                    ));
                }
                ra = reduce_turns(ra);
                while ra >= 2.0 * DPI {
                    ra -= 2.0 * DPI;
                }
                while ra < 0.0 {
                    ra += 2.0 * DPI;
                }
                self.corners.push(MeshCorner {
                    ra,
                    dec,
                    cosdec: crate::math::cos(dec),
                    cells: vec![c],
                    dist: UNREACHED,
                    dist2: UNREACHED,
                    prev_dist_backtrack: UNREACHED,
                    ..Default::default()
                });
                let id = self.corners.len() - 1;
                self.cells[c].corners[k] = id;
                list.push(id);
            }
        }
        let _ = base;

        let tol = self.tol;
        for loop_ in 0..=usize::from(cross) {
            let loop_ = loop_ == 1;
            let mut index = list.clone();
            {
                let corners = &self.corners;
                merge_sort_by(&mut index, &|a, b| {
                    comp_corner(&corners[a], &corners[b], tol, true, loop_)
                });
            }
            let mut removed = vec![false; index.len()];
            let mut root = index[0];
            for (i, &cur) in index.iter().enumerate().skip(1) {
                if comp_corner(&self.corners[root], &self.corners[cur], tol, false, loop_) == 0 {
                    if self.corners[root].cells.len() + self.corners[cur].cells.len() > 4 {
                        return Err(AstError::new(
                            ErrorCode::Inter,
                            "astRegBaseMesh(Moc): Corner is used more than 4 times (internal \
                             programming error).",
                        ));
                    }
                    let moved = std::mem::take(&mut self.corners[cur].cells);
                    for &c in &moved {
                        let Some(k) = self.cells[c].corners.iter().position(|&x| x == cur) else {
                            return Err(AstError::new(
                                ErrorCode::Inter,
                                "astRegBaseMesh(Moc): Orphaned Corner (internal programming \
                                 error).",
                            ));
                        };
                        self.cells[c].corners[k] = root;
                    }
                    self.corners[root].cells.extend(moved);
                    removed[i] = true;
                } else {
                    root = cur;
                }
            }
            let gone: std::collections::HashSet<usize> = index
                .iter()
                .zip(&removed)
                .filter(|&(_, &r)| r)
                .map(|(&c, _)| c)
                .collect();
            if sort {
                list = index;
            }
            list.retain(|c| !gone.contains(c));
        }

        for &id in &list {
            let interior_cell = self.corners[id]
                .cells
                .iter()
                .any(|&c| self.cells[c].interior);
            let corner = &mut self.corners[id];
            if interior_cell {
                corner.interior = true;
            }
            if !corner.interior {
                if corner.cells.len() == 3 {
                    let dectol = tol;
                    let ratol = dectol / crate::math::cos(THETAX);
                    let ra = corner.ra;
                    if ((ra.abs() < ratol)
                        || (ra - DPIBY2).abs() < ratol
                        || (ra - DPI).abs() < ratol
                        || (ra - 3.0 * DPIBY2).abs() < ratol
                        || (ra - 2.0 * DPI).abs() < ratol)
                        && ((corner.dec - THETAX).abs() < dectol
                            || (corner.dec + THETAX).abs() < dectol)
                    {
                        corner.interior = true;
                    }
                } else if corner.cells.len() == 4 {
                    corner.interior = true;
                }
            }
            if isolated && !self.corners[id].interior {
                let cells = self.corners[id].cells.clone();
                if cells.len() < 2 {
                    self.corners[id].isolated = true;
                } else if cells.len() == 2 {
                    let (a, b) = (self.cells[cells[0]].corners, self.cells[cells[1]].corners);
                    // bl, tl, tr, br
                    let edge = a[1] == b[0] || a[2] == b[1] || a[3] == b[2] || a[0] == b[3];
                    if !edge {
                        self.corners[id].isolated = true;
                    }
                }
            }
        }
        if isolated {
            for &c in chain {
                let k = self.cells[c].corners;
                if k.iter().all(|&id| self.corners[id].isolated) {
                    self.cells[c].isolated = true;
                }
            }
        }
        Ok(list)
    }

    /// The part of moc.c `RegBaseMesh` that walks round each perimeter of
    /// the cells in `chain`, whose corners `list` holds in C's order, and
    /// returns its `meshdist`: the index in the mesh of each corner, in order
    /// round each perimeter, a negative index starting each perimeter after
    /// the first and each perimeter closed by repeating its first index.
    /// Isolated cells, which touch the rest only at a corner, or not at all,
    /// are each a perimeter of their four corners at the end.
    fn trace_perimeters(&mut self, list: &[usize], chain: &[usize]) -> AstResult<Vec<i32>> {
        let err = |what: &str| {
            AstError::new(
                ErrorCode::Inter,
                format!("astRegBaseMesh(Moc): {what} (internal programming error)."),
            )
        };

        // The distance to each corner on a perimeter, starting each
        // perimeter at the first corner in the list not yet reached.
        let mut dist: i32 = 0;
        while let Some(&start) = list.iter().find(|&&k| {
            let c = &self.corners[k];
            !(c.interior || c.isolated || c.dist != UNREACHED)
        }) {
            let mut corner = start;
            let mut old_corner: Option<usize> = None;
            let mut prev_dist = UNREACHED;
            let mut is_backtrack = false;
            loop {
                if is_backtrack {
                    prev_dist = self.corners[corner].prev_dist_backtrack;
                    is_backtrack = false;
                } else {
                    let c = &mut self.corners[corner];
                    if c.dist == UNREACHED {
                        c.dist = dist;
                        dist += 1;
                        if old_corner.is_none() {
                            c.dist = -c.dist;
                        }
                    } else if c.dist2 == UNREACHED {
                        c.dist2 = dist;
                        dist += 1;
                    } else {
                        return Err(err("Corner found in more than 2 regions"));
                    }
                    if let Some(old) = old_corner {
                        c.path_start = Some(start);
                        c.path_backtrack = Some(old);
                        c.prev_dist_backtrack = prev_dist;
                    } else {
                        c.path_backtrack = None;
                        c.prev_dist_backtrack = UNREACHED;
                    }
                    c.path_wrong = [None; 4];
                }

                // The cells to look for the next corner in, in order of
                // preference: away from the cell holding the previous corner,
                // and, at a corner of three cells, first to the cell
                // diagonally opposite that one.
                let used = self.corners[corner].cells.clone();
                let holds_old =
                    |cell: usize| old_corner.is_some_and(|o| self.cells[cell].corners.contains(&o));
                let mut cells: [Option<usize>; 3] = [None; 3];
                match used.len() {
                    1 => cells[0] = Some(used[0]),
                    2 => {
                        if holds_old(used[0]) {
                            cells[0] = Some(used[1]);
                            cells[1] = Some(used[0]);
                        } else {
                            cells[0] = Some(used[0]);
                            cells[1] = Some(used[1]);
                        }
                    }
                    3 => {
                        let icell = if old_corner.is_some() {
                            (0..3)
                                .find(|&i| holds_old(used[i]))
                                .ok_or_else(|| err("Old corner not found"))?
                        } else {
                            0
                        };
                        cells[2] = Some(used[icell]);
                        cells[0] = Some(used[(icell + 1) % 3]);
                        cells[1] = Some(used[(icell + 2) % 3]);
                        let k2 = self.cells[used[icell]].corners;
                        let k1 = self.cells[used[(icell + 2) % 3]].corners;
                        if (k2[TR] == corner && k1[BL] == corner)
                            || (k2[BR] == corner && k1[TL] == corner)
                            || (k2[BL] == corner && k1[TR] == corner)
                            || (k2[TL] == corner && k1[BR] == corner)
                        {
                            cells.swap(0, 1);
                        }
                    }
                    n => {
                        return Err(err(&format!("Boundary corner used by {n} cells")));
                    }
                }

                // The next corner clockwise round a cell that is on the
                // boundary and not yet on this perimeter. The second pass
                // allows a corner another perimeter reached, where two touch;
                // a step back over the perimeter just walked is remembered as
                // wrong and the search tried again.
                let mut new_corner: Option<usize> = None;
                let mut i_try = 0;
                while i_try < 4 && new_corner.is_none() {
                    let mut i_pass = 0;
                    while i_pass < 2 && new_corner.is_none() {
                        let mut icell = 0;
                        while icell < 3 && new_corner.is_none() {
                            if let Some(cell) = cells[icell] {
                                let k = self.cells[cell].corners;
                                let interior = |i: usize| self.corners[k[i]].interior;
                                new_corner = if corner == k[BL] && !interior(TL) {
                                    Some(k[TL])
                                } else if corner == k[TL] && !interior(TR) {
                                    Some(k[TR])
                                } else if corner == k[TR] && !interior(BR) {
                                    Some(k[BR])
                                } else if corner == k[BR] && !interior(BL) {
                                    Some(k[BL])
                                } else {
                                    None
                                };
                                if let Some(nc) = new_corner {
                                    let n = &self.corners[nc];
                                    let reached = if i_pass == 1 {
                                        n.dist2 != UNREACHED
                                    } else {
                                        n.dist != UNREACHED
                                    };
                                    if n.path_start == Some(start)
                                        || reached
                                        || self.corners[corner].path_wrong.contains(&Some(nc))
                                    {
                                        new_corner = None;
                                    }
                                }
                                // The boundary cannot run between two corners
                                // of a neighbouring cell.
                                for other in [cells[(icell + 1) % 3], cells[(icell + 2) % 3]] {
                                    if let (Some(nc), Some(oc)) = (new_corner, other)
                                        && self.cells[oc].corners.contains(&nc)
                                    {
                                        new_corner = None;
                                    }
                                }
                            }
                            icell += 1;
                        }
                        if let Some(nc) = new_corner {
                            if i_pass == 1 {
                                let new_dist = self.corners[nc].dist;
                                if new_dist != UNREACHED
                                    && prev_dist != UNREACHED
                                    && (new_dist == prev_dist.abs() + 1
                                        || prev_dist == new_dist.abs() + 1)
                                {
                                    self.corners[corner].path_wrong[i_try] = Some(nc);
                                    new_corner = None;
                                    break;
                                }
                                prev_dist = new_dist;
                            } else {
                                prev_dist = UNREACHED;
                            }
                        }
                        i_pass += 1;
                    }
                    i_try += 1;
                }

                if new_corner == Some(start) {
                    break;
                }
                let Some(next) = new_corner else {
                    // A dead end, such as a one-corner link into a hole:
                    // undo this corner's distance and step back.
                    let Some(back) = self.corners[corner].path_backtrack else {
                        return Err(err("Next perimeter corner is undefined"));
                    };
                    dist -= 1;
                    let c = &mut self.corners[corner];
                    if c.dist2 == dist {
                        c.dist2 = UNREACHED;
                    } else if c.dist == dist {
                        c.dist = UNREACHED;
                    }
                    corner = back;
                    old_corner = self.corners[corner].path_backtrack;
                    is_backtrack = true;
                    continue;
                };
                if self.corners[next].interior {
                    return Err(err("Next perimeter corner is interior"));
                }
                old_corner = Some(corner);
                corner = next;
            }
        }

        // Isolated cells whose corners a perimeter has walked round in order
        // are on it; the others are drawn separately.
        for &k in list {
            if !self.corners[k].interior {
                self.corners[k].isolated = false;
            }
        }
        let consecutive = |a: &MeshCorner, b: &MeshCorner| {
            (a.dist.abs() == b.dist.abs() + 1)
                || (b.dist.abs() == a.dist.abs() + 1)
                || (a.dist2 != UNREACHED
                    && (a.dist2 == b.dist.abs() + 1 || b.dist.abs() == a.dist2 + 1))
                || (b.dist2 != UNREACHED
                    && (a.dist.abs() == b.dist2 + 1 || b.dist2 == a.dist.abs() + 1))
                || (a.dist2 != UNREACHED
                    && b.dist2 != UNREACHED
                    && (a.dist2 == b.dist2 + 1 || b.dist2 == a.dist2 + 1))
        };
        let mut nisolated = 0;
        for &cell in chain.iter().rev() {
            if !self.cells[cell].isolated {
                continue;
            }
            let k = self.cells[cell].corners;
            let c = |i: usize| &self.corners[k[i]];
            if k.iter().all(|&i| self.corners[i].dist != UNREACHED)
                && consecutive(c(TL), c(TR))
                && consecutive(c(TR), c(BR))
                && consecutive(c(BR), c(BL))
                && consecutive(c(BL), c(TL))
            {
                self.cells[cell].isolated = false;
            } else {
                nisolated += 1;
                for i in [TL, TR, BR, BL] {
                    self.corners[k[i]].isolated = true;
                }
            }
        }

        // The number of corners in the mesh, and of places on a perimeter.
        let mut npoint1 = 0;
        let mut npoint2 = 0;
        for &k in list {
            let c = &self.corners[k];
            if c.interior {
                continue;
            }
            npoint1 += 1;
            if c.dist != UNREACHED {
                npoint2 += 1;
                if c.dist2 != UNREACHED {
                    npoint2 += 1;
                }
            } else if !c.isolated {
                return Err(err("Non-isolated exterior cell was not assigned to a path"));
            }
        }

        // Invert the distances into mesh indices in order round the
        // perimeters, then add the isolated cells.
        let npoint = npoint2 + 4 * nisolated;
        let mut meshdist = vec![0_i32; npoint];
        let length_err = || err("Initial mesh distance array has wrong length");
        let mut ndis = 1;
        let mut icorner: i32 = 0;
        for &k in list {
            if self.corners[k].interior {
                continue;
            }
            let (d, d2) = (self.corners[k].dist, self.corners[k].dist2);
            if d != UNREACHED {
                if d >= 0 {
                    *meshdist.get_mut(d as usize).ok_or_else(length_err)? = icorner;
                } else {
                    *meshdist.get_mut((-d) as usize).ok_or_else(length_err)? = -icorner;
                    ndis += 1;
                }
                if d2 != UNREACHED {
                    *meshdist.get_mut(d2 as usize).ok_or_else(length_err)? = icorner;
                }
            }
            self.corners[k].icorner = icorner;
            icorner += 1;
        }
        for &cell in chain.iter().rev() {
            if !self.cells[cell].isolated {
                continue;
            }
            ndis += 1;
            let k = self.cells[cell].corners;
            for (i, sign) in [(TL, -1), (TR, 1), (BR, 1), (BL, 1)] {
                *meshdist.get_mut(dist as usize).ok_or_else(length_err)? =
                    sign * self.corners[k[i]].icorner;
                dist += 1;
            }
        }
        if icorner != npoint1 {
            return Err(err("PointSet array has wrong length"));
        }
        if dist as usize != npoint {
            return Err(length_err());
        }

        // Close each perimeter by repeating its first index after its last.
        let mut newdist = Vec::with_capacity(npoint + ndis);
        let mut dstart = meshdist.first().copied().unwrap_or(0);
        for &m in &meshdist {
            if m < 0 {
                newdist.push(dstart);
                dstart = -m;
            }
            newdist.push(m);
        }
        newdist.push(dstart);
        if newdist.len() != npoint + ndis {
            return Err(err("Mesh distance array has wrong length"));
        }
        Ok(newdist)
    }

    /// moc.c `AppendChildren`: the four cells at `order + 1` into which
    /// `cell` divides, appended to `chain`, interior if it is.
    fn append_children(&mut self, cell: usize, chain: &mut Vec<usize>) {
        let gx0 = 2 * self.cells[cell].ix - 1;
        let gy0 = 2 * self.cells[cell].iy - 1;
        let interior = self.cells[cell].interior;
        for iy in 0..2 {
            for ix in 0..2 {
                let id = self.make_cell(gx0 + ix, gy0 + iy, chain);
                self.cells[id].interior = interior;
            }
        }
    }
}

impl Moc {
    /// moc.c `RegBaseMesh`: a point at every corner of a normalized cell
    /// that lies on the boundary, in ICRS, sorted by Dec then RA, all RA in
    /// [0, 2PI[. An empty Moc, or one of the whole sky, has no boundary and
    /// gives one bad point. MeshSize is not used.
    fn base_mesh_rows(&self) -> AstResult<Vec<Vec<f64>>> {
        self.with_base_mesh(|mesh, _| mesh.to_vec())
    }

    /// Call `f` with the cached [`base_mesh_rows`](Self::base_mesh_rows)
    /// and moc.c's `meshdist`: the mesh indices in order round each
    /// perimeter, a negative one starting another perimeter, each perimeter
    /// closed by repeating its first index. A Moc with no boundary has the
    /// one index 0. The cache is borrowed while `f` runs.
    fn with_base_mesh<R>(&self, f: impl FnOnce(&[Vec<f64>], &[i32]) -> R) -> AstResult<R> {
        if self.cache.borrow().basemesh.is_none() {
            let mesh = self.make_base_mesh()?;
            self.cache.borrow_mut().basemesh = Some(mesh);
        }
        let cache = self.cache.borrow();
        let (mesh, meshdist) = cache.basemesh.as_ref().expect("the mesh was cached above");
        Ok(f(mesh, meshdist))
    }

    /// The mesh and `meshdist` [`with_base_mesh`](Self::with_base_mesh)
    /// caches.
    fn make_base_mesh(&self) -> AstResult<(Vec<Vec<f64>>, Vec<i32>)> {
        let maxorder_attr = self.max_order();
        let full_sky = self.nrange() == 1
            && self.range[0] == 0
            && self.range[1] == 12 * (1_i64 << (2 * maxorder_attr)) - 1;
        let mesh = if self.nrange() == 0 || full_sky {
            (vec![vec![BAD_VALUE, BAD_VALUE]], vec![0])
        } else {
            self.trace_mesh()?
        };
        Ok(mesh)
    }

    fn trace_mesh(&self) -> AstResult<(Vec<Vec<f64>>, Vec<i32>)> {
        let tol = 0.1 * DD2R * order_to_res(self.max_order()) / 3600.0;
        let mut mesh = Mesh {
            moc: self,
            tol,
            cells: Vec::new(),
            corners: Vec::new(),
        };
        let mut chains: Vec<Vec<usize>> = vec![Vec::new(); (MOC_MAX_ORDER + 2) as usize];
        let norm = self.with_norm("astRegBaseMesh", |norm, _| norm.to_vec())?;
        let mut minorder = -1;
        let mut maxorder = -1;
        for nuniq in norm {
            let (order, npix) = decode_nuniq(nuniq);
            let (ix, iy) = nested_to_xy(npix, order);
            let mut chain = std::mem::take(&mut chains[order as usize]);
            mesh.make_cell(ix, iy, &mut chain);
            chains[order as usize] = chain;
            if minorder == -1 {
                minorder = order;
            }
            maxorder = order;
        }

        for order in minorder..maxorder {
            let o = order as usize;
            if chains[o].is_empty() {
                continue;
            }
            let chain = std::mem::take(&mut chains[o]);
            mesh.make_corners(order, &chain, false, false)?;
            for &c in chain.iter().rev() {
                if mesh.cells[c]
                    .corners
                    .iter()
                    .all(|&k| mesh.corners[k].interior)
                {
                    mesh.cells[c].interior = true;
                }
            }
            let mut next = std::mem::take(&mut chains[o + 1]);
            for &c in chain.iter().rev() {
                let core = mesh.cells[c].corners.iter().all(|&k| {
                    mesh.corners[k]
                        .cells
                        .iter()
                        .all(|&n| mesh.cells[n].interior)
                });
                if core {
                    if !mesh.cells[c].interior {
                        return Err(AstError::new(
                            ErrorCode::Inter,
                            "astRegBaseMesh(Moc): Core cell not flagged as interior (internal \
                             programming error).",
                        ));
                    }
                } else {
                    mesh.append_children(c, &mut next);
                }
            }
            chains[o + 1] = next;
        }

        let chain = std::mem::take(&mut chains[maxorder as usize]);
        let corners = mesh.make_corners(maxorder, &chain, true, true)?;
        let meshdist = mesh.trace_perimeters(&corners, &chain)?;
        let rows = corners
            .iter()
            .filter(|&&k| !mesh.corners[k].interior)
            .map(|&k| vec![mesh.corners[k].ra, mesh.corners[k].dec])
            .collect();
        Ok((rows, meshdist))
    }
}

// ============================================================================
// MOC text and data
// ============================================================================

/// The cells of a normalized [`Moc`] as the NUNIQ values of the MOC
/// recommendation, the column of a FITS binary table.
///
/// The values are 4-byte integers while the Moc's
/// [MaxOrder](Moc::max_order) is below 14, and 8-byte ones otherwise, as
/// [MocType](Moc::moc_type) says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MocData {
    /// 4-byte values, for a [MocType](Moc::moc_type) of 4.
    Int32(Vec<i32>),
    /// 8-byte values, for a [MocType](Moc::moc_type) of 8.
    Int64(Vec<i64>),
}

/// The highest HEALPix order a Moc can use (`AST__MXORDHPX`).
const MXORDHPX: i32 = MOC_MAX_ORDER;

/// The largest number of cells the initial grid placed over a Region or
/// pixel mask may hold when MinOrder has not been set; the grid starts at a
/// lower order than the default MinOrder if it would otherwise hold more.
// C: moc.c MAXBOX
const MAXBOX: i64 = 262144;

/// The number of cells of the initial grid tested at one time, which bounds
/// the memory used for the test points whatever the size of the grid.
// C: moc.c BOXCHUNK
const BOXCHUNK: i64 = 65536;

/// The largest value that can have another decimal digit appended without
/// overflowing an `i64` (moc.c `MXVALUE`).
const MXVALUE: i64 = (i64::MAX - 9) / 10;

/// C's `isspace` in the "C" locale.
fn c_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// At most `n` bytes of `text` from `at`, stopping at a null, as C's
/// `%.<n>s` prints them.
fn snippet(text: &[u8], at: usize, n: usize) -> String {
    let rest = text.get(at..).unwrap_or(&[]);
    let end = rest
        .iter()
        .take(n)
        .position(|&c| c == 0)
        .unwrap_or(rest.len().min(n));
    String::from_utf8_lossy(&rest[..end]).into_owned()
}

impl Moc {
    /// Combine a MOC read from a FITS binary table with the Moc.
    ///
    /// `data` holds the column of the table, the NUNIQ values of the MOC
    /// recommendation, as 4-byte or 8-byte signed integers (`i32` or `i64`).
    /// `cmode` says how the two are combined:
    ///
    /// - [`CmpOperator::And`]: the intersection of the Moc and the data.
    /// - [`CmpOperator::Or`]: their union.
    /// - [`CmpOperator::Xor`]: their exclusive disjunction.
    ///
    /// If `negate` is true, the cells combined with the Moc are those the
    /// data do not include, rather than those they do.
    ///
    /// If [MaxOrder](Self::max_order) is not set, it is set to `maxorder`,
    /// or, if that is negative, to the highest order in the data, which
    /// takes longer to find.
    /// Cells in the data at an order above MaxOrder are degraded to it.
    /// Empty `data` with [`CmpOperator::And`] empties the Moc.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Invar`] if `maxorder` is above [`MOC_MAX_ORDER`], or
    ///   MaxOrder is not set and the order it would be set to is.
    /// - [`ErrorCode::Inmoc`] if a value is below 4, which encodes no cell;
    ///   the Moc is then unchanged.
    #[doc(alias = "astAddMocData")]
    pub fn add_moc_data<T: Copy + Into<i64>>(
        &mut self,
        cmode: CmpOperator,
        negate: bool,
        maxorder: i32,
        data: &[T],
    ) -> AstResult<()> {
        let method = "astAddMocData";
        if maxorder > MXORDHPX {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "{method}(Moc): Invalid value ({maxorder}) supplied for parameter \
                     'maxorder' - must be no greater than {MXORDHPX}."
                ),
            ));
        }
        if data.is_empty() {
            if cmode == CmpOperator::And {
                self.range.clear();
                self.clear_cache();
            }
            return Ok(());
        }
        if let Some((icell, nuniq)) = data
            .iter()
            .map(|&v| v.into())
            .enumerate()
            .find(|&(_, v)| v < 4)
        {
            return Err(AstError::new(
                ErrorCode::Inmoc,
                format!(
                    "{method}(Moc): Invalid NUNIQ value ({nuniq}) at element {icell} of the \
                     supplied data - must be at least 4."
                ),
            ));
        }
        let maxorder = if self.test_max_order() {
            self.max_order()
        } else {
            let mut order = maxorder;
            if order < 0 {
                for &v in data {
                    order = order.max(decode_nuniq(v.into()).0);
                }
            }
            self.store_max_order(order)?;
            order
        };
        let nold = self.nrange();
        for &v in data {
            let (order, npix) = decode_nuniq(v.into());
            let shift = 2 * (maxorder - order);
            if shift > 0 {
                self.range
                    .extend([npix << shift, ((npix + 1) << shift) - 1]);
            } else {
                self.range.extend([npix >> -shift, npix >> -shift]);
            }
        }
        self.moc_norm(negate, cmode, nold, maxorder, method)
    }

    /// The values of the FITS binary table describing the Moc.
    ///
    /// Such a table has a single column in which each row holds the NUNIQ
    /// value of one cell of the normalized Moc, as the MOC recommendation
    /// describes.
    /// There are [MocLength](Self::moc_length) values, of the size
    /// [MocType](Self::moc_type) gives.
    /// [`get_moc_header`](Self::get_moc_header) gives the headers of the
    /// table.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Bgmoc`] as for [`moc_length`](Self::moc_length).
    #[doc(alias = "astGetMocData")]
    pub fn get_moc_data(&self) -> AstResult<MocData> {
        self.with_norm("astGetMocData", |norm, is32| {
            if is32 && !norm.is_empty() {
                MocData::Int32(norm.iter().map(|&v| v as i32).collect())
            } else {
                MocData::Int64(norm.to_vec())
            }
        })
    }

    /// The headers of the FITS binary table extension describing the Moc,
    /// as the MOC recommendation describes them.
    ///
    /// [`get_moc_data`](Self::get_moc_data) gives the values of the table.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Bgmoc`] as for [`moc_length`](Self::moc_length), and
    /// passes on the error of storing a header in the [`FitsChan`].
    #[doc(alias = "astGetMocHeader")]
    pub fn get_moc_header(&self) -> AstResult<FitsChan> {
        let mtype = self.moc_type()?;
        let moclen = self.moc_length()?;
        let maxorder = self.max_order();
        let mut fc = FitsChan::new()?;
        fc.set_fits_s(
            "XTENSION",
            "BINTABLE",
            "HEALPix Multi Order Coverage map",
            true,
        )?;
        fc.set_fits_i("BITPIX", 8, "", true)?;
        fc.set_fits_i("NAXIS", 2, "", true)?;
        fc.set_fits_i("NAXIS1", mtype, "Bytes per row", true)?;
        fc.set_fits_i("NAXIS2", moclen as i32, "No. of rows", true)?;
        fc.set_fits_i("PCOUNT", 0, "", true)?;
        fc.set_fits_i("GCOUNT", 1, "", true)?;
        fc.set_fits_i("TFIELDS", 1, "", true)?;
        fc.set_fits_s("TFORM1", if mtype == 4 { "1J" } else { "1K" }, "", true)?;
        fc.set_fits_s("TTYPE1", "UNIQ", "HEALPix UNIQ pixel number", true)?;
        fc.set_fits_s("PIXTYPE", "HEALPIX", "HEALPix magic code", true)?;
        fc.set_fits_s("ORDERING", "NUNIQ", "NUNIQ coding method", true)?;
        fc.set_fits_s("COORDSYS", "C", "ICRS coordinates", true)?;
        fc.set_fits_i("MOCORDER", maxorder, "MOC resolution (best order)", true)?;
        fc.set_fits_s("MOCTOOL", PACKAGE_STRING, "Name of the MOC generator", true)?;
        Ok(fc)
    }

    /// Combine a MOC in the string or JSON serialization of the MOC
    /// recommendation with the Moc, returning whether `text` was JSON.
    ///
    /// The serialization is decided by the first character that is not
    /// white space: `{` for JSON, a digit for the string form.
    /// The text ends at its first null character, if it has one.
    /// `cmode`, `negate` and `maxorder` are as for
    /// [`add_moc_data`](Self::add_moc_data): MaxOrder, if not set, becomes
    /// `maxorder` or the highest order in the text, and cells in the text at
    /// an order above MaxOrder are degraded to it.
    /// Empty `text` with [`CmpOperator::And`] empties the Moc.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Invar`] as for [`add_moc_data`](Self::add_moc_data).
    /// - [`ErrorCode::Inmoc`] if the text cannot be read as a MOC, for
    ///   instance if it starts with anything but `{` or a digit, gives no
    ///   order, or gives a cell index beyond the cells at its order; the Moc
    ///   is then unchanged.
    #[doc(alias = "astAddMocString")]
    pub fn add_moc_string(
        &mut self,
        cmode: CmpOperator,
        negate: bool,
        maxorder: i32,
        text: &str,
    ) -> AstResult<bool> {
        let method = "astAddMocString";
        if maxorder > MXORDHPX {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "{method}(Moc): Invalid value ({maxorder}) supplied for parameter \
                     'maxorder' - must be no greater than {MXORDHPX}."
                ),
            ));
        }
        if text.is_empty() {
            if cmode == CmpOperator::And {
                self.range.clear();
                self.clear_cache();
            }
            return Ok(false);
        }
        let nold = self.nrange();
        let json = self.add_moc_text(maxorder, [text.as_bytes()], method)?;
        let maxorder = self.max_order();
        self.moc_norm(negate, cmode, nold, maxorder, method)?;
        Ok(json)
    }

    /// The Moc in the string or JSON serialization of the MOC
    /// recommendation.
    ///
    /// `json` chooses JSON; otherwise the string serialization is used.
    ///
    /// # Errors
    ///
    /// [`ErrorCode::Bgmoc`] as for [`moc_length`](Self::moc_length).
    #[doc(alias = "astGetMocString")]
    pub fn get_moc_string(&self, json: bool) -> AstResult<String> {
        let mut out = String::new();
        self.get_moc_text(json, 80, &mut |chunk| {
            out.push_str(chunk);
            Ok(())
        })?;
        Ok(out)
    }

    /// moc.c `astAddMocText`: append to the Moc's ranges the cells of a MOC
    /// in the string or JSON serialization, read from the successive
    /// `chunks` of its text, returning whether it was JSON. The ranges are
    /// at MaxOrder, which, if not set, becomes `maxorder` or, if that is
    /// negative, the highest order in the text. They are not normalized.
    pub(crate) fn add_moc_text(
        &mut self,
        maxorder: i32,
        chunks: impl IntoIterator<Item = impl AsRef<[u8]>>,
        method: &str,
    ) -> AstResult<bool> {
        if maxorder > MXORDHPX {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "{method}(Moc): Invalid value ({maxorder}) supplied for parameter \
                     'maxorder' - must be no greater than {MXORDHPX}."
                ),
            ));
        }
        let bad = |kind: &str, text: &[u8], detail: String| {
            AstError::new(
                ErrorCode::Inmoc,
                format!("{method}(Moc): {kind}: '{}...'", snippet(text, 0, 30)),
            )
            .with_context(detail)
        };
        let invalid_json =
            |text: &[u8], detail: String| bad("Invalid JSON MOC supplied", text, detail);
        let invalid_string =
            |text: &[u8], detail: String| bad("Invalid string MOC supplied", text, detail);

        // The cells read at each order, as ranges of NPIX values, first and
        // last: a range is not expanded into its cells, of which there can
        // be very many (moc.c `astAddMocText`).
        let mut orders: Vec<Vec<(i64, i64)>> = vec![Vec::new(); (MXORDHPX + 1) as usize];
        let mut mxord = -1;
        let mut order: i32 = -1;
        let mut npix: i64 = 0;
        let mut isrange = false;
        let mut npix0: i64 = 0;
        let mut state = 0;
        let mut json = false;
        let mut first = false;

        for text in chunks {
            let text = text.as_ref();
            let mut pt = 0;
            while pt < text.len() && text[pt] != 0 {
                let c = text[pt];
                let at = || snippet(text, pt, 15);
                if state == 0 {
                    if c == b'{' {
                        json = true;
                        state = 1;
                    } else if c.is_ascii_digit() {
                        // Read the digit again as the start of the first value.
                        json = false;
                        state = 1;
                        continue;
                    } else if !c_isspace(c) {
                        return Err(AstError::new(
                            ErrorCode::Inmoc,
                            format!(
                                "{method}(Moc): Invalid textual MOC supplied: '{}...'",
                                snippet(text, pt, 30)
                            ),
                        )
                        .with_context(
                            "Cannot determine the serialisation from the first character.",
                        ));
                    }
                } else if json {
                    match state {
                        1 => {
                            if c == b'"' {
                                order = 0;
                                state = 2;
                            } else if c == b'}' && order < 0 {
                                state = 9;
                            } else if !c_isspace(c) {
                                return Err(invalid_json(
                                    text,
                                    format!("Expected double quote at '{}'.", at()),
                                ));
                            }
                        }
                        2 => {
                            if c.is_ascii_digit() {
                                order = i32::from(c - b'0') + 10 * order;
                                if order > MXORDHPX {
                                    return Err(bad(
                                        "Error reading JSON MOC",
                                        text,
                                        format!("Invalid MOC order {order} encountrered."),
                                    ));
                                }
                            } else if c == b'"' {
                                state = 3;
                            } else {
                                return Err(invalid_json(
                                    text,
                                    format!("Expected double quote or digit at '{}'.", at()),
                                ));
                            }
                        }
                        3 => {
                            if c == b':' {
                                state = 4;
                            } else if !c_isspace(c) {
                                return Err(invalid_json(
                                    text,
                                    format!("Expected colon at '{}'.", at()),
                                ));
                            }
                        }
                        4 => {
                            if c == b'[' {
                                first = true;
                                state = 5;
                            } else if !c_isspace(c) {
                                return Err(invalid_json(
                                    text,
                                    format!("Expected opening square bracket at '{}'.", at()),
                                ));
                            }
                        }
                        5 => {
                            if c.is_ascii_digit() {
                                state = 6;
                                npix = i64::from(c - b'0');
                            } else if first && c == b']' {
                                mxord = mxord.max(order);
                                state = 8;
                            } else if !c_isspace(c) {
                                return Err(invalid_json(
                                    text,
                                    format!("Expected digit at '{}'.", at()),
                                ));
                            }
                        }
                        6 => {
                            first = false;
                            if c.is_ascii_digit() {
                                if npix > MXVALUE {
                                    return Err(invalid_json(
                                        text,
                                        format!("Value too large at '{}'.", at()),
                                    ));
                                }
                                npix = i64::from(c - b'0') + 10 * npix;
                            } else if c_isspace(c) {
                                state = 7;
                            } else if c == b',' {
                                state = 5;
                            } else if c == b']' {
                                state = 8;
                            } else {
                                return Err(invalid_json(
                                    text,
                                    format!(
                                        "Expected digit, comma or closing square bracket at '{}'.",
                                        at()
                                    ),
                                ));
                            }
                            if state != 6 {
                                let list = &mut orders[order as usize];
                                if list.is_empty() {
                                    mxord = mxord.max(order);
                                }
                                list.push((npix, npix));
                            }
                        }
                        7 => {
                            if c == b',' {
                                state = 5;
                            } else if c == b']' {
                                state = 8;
                            } else if !c_isspace(c) {
                                return Err(invalid_json(
                                    text,
                                    format!(
                                        "Expected comma or closing square bracket at '{}'.",
                                        at()
                                    ),
                                ));
                            }
                        }
                        8 => {
                            if c == b',' {
                                state = 1;
                            } else if c == b'}' {
                                state = 9;
                            } else if !c_isspace(c) {
                                return Err(invalid_json(
                                    text,
                                    format!("Expected comma or closing curly brace at '{}'.", at()),
                                ));
                            }
                        }
                        _ => {
                            if !c_isspace(c) {
                                return Err(invalid_json(
                                    text,
                                    format!(
                                        "Illegal non-blank characters following final closing curly brace at '{}'.",
                                        at()
                                    ),
                                ));
                            }
                        }
                    }
                } else if state == 1 {
                    if c.is_ascii_digit() {
                        npix = i64::from(c - b'0');
                        state = 2;
                    } else if !c_isspace(c) {
                        return Err(invalid_string(
                            text,
                            format!("Expected digit at '{}'.", at()),
                        ));
                    }
                } else if c.is_ascii_digit() {
                    if npix > MXVALUE {
                        return Err(invalid_string(
                            text,
                            format!("Value too large at '{}'.", at()),
                        ));
                    }
                    npix = i64::from(c - b'0') + 10 * npix;
                } else if c_isspace(c) || c == b',' {
                    if order < 0 {
                        return Err(invalid_string(
                            text,
                            "No order value found at start of string.".to_string(),
                        ));
                    }
                    if !isrange {
                        npix0 = npix;
                    } else if npix >= npix0 {
                        isrange = false;
                    } else {
                        return Err(invalid_string(
                            text,
                            format!("Range start ({npix0}) is after range end ({npix})."),
                        ));
                    }
                    orders[order as usize].push((npix0, npix));
                    state = 1;
                } else if c == b'/' {
                    if npix > i64::from(MXORDHPX) {
                        return Err(bad(
                            "Error reading string MOC",
                            text,
                            format!("Invalid MOC order {npix} encountrered."),
                        ));
                    }
                    order = npix as i32;
                    mxord = mxord.max(order);
                    state = 1;
                } else if c == b'-' {
                    isrange = true;
                    npix0 = npix;
                    state = 1;
                } else {
                    return Err(invalid_string(
                        text,
                        format!("Illegal character at '{}'.", at()),
                    ));
                }
                pt += 1;
            }
        }

        // After the last chunk C's text pointer is null, so messages quote
        // nothing.
        let end: &[u8] = &[];
        if state == 0 {
            return Err(AstError::new(
                ErrorCode::Inmoc,
                format!("{method}(Moc): Blank MOC text supplied."),
            ));
        } else if json {
            if state != 9 {
                return Err(invalid_json(
                    end,
                    "No closing curly brace found.".to_string(),
                ));
            }
        } else if state == 2 {
            if order < 0 {
                return Err(invalid_string(
                    end,
                    "No order value found at start of string.".to_string(),
                ));
            } else if isrange && npix < npix0 {
                return Err(invalid_string(
                    end,
                    format!("Range start ({npix0}) is after range end ({npix})."),
                ));
            }
            if !isrange {
                npix0 = npix;
            }
            orders[order as usize].push((npix0, npix));
        }

        for (o, values) in orders.iter().enumerate() {
            let ncell = 12 * (1_i64 << (2 * o));
            // A range does not end before it starts, so only its last value
            // needs checking.
            if let Some(&(_, v)) = values.iter().find(|&&(_, hi)| hi >= ncell) {
                return Err(AstError::new(
                    ErrorCode::Inmoc,
                    format!(
                        "{method}(Moc): Invalid NPIX value ({v}) for order {o} in the supplied \
                         MOC - there are {ncell} cells at that order."
                    ),
                ));
            }
        }

        let maxorder = if self.test_max_order() {
            self.max_order()
        } else {
            let order = if maxorder >= 0 {
                maxorder
            } else if mxord >= 0 {
                mxord
            } else {
                return Err(AstError::new(
                    ErrorCode::Inmoc,
                    format!("{method}(Moc): Failed to read string MOC."),
                )
                .with_context("No order value found."));
            };
            self.store_max_order(order)?;
            order
        };

        for (o, values) in orders
            .iter()
            .enumerate()
            .take((maxorder.max(mxord) + 1) as usize)
        {
            let shift = 2 * (maxorder - o as i32);
            for &(lo, hi) in values {
                if shift > 0 {
                    self.range.extend([lo << shift, ((hi + 1) << shift) - 1]);
                } else {
                    self.range.extend([lo >> -shift, hi >> -shift]);
                }
            }
        }
        Ok(json)
    }

    /// Write the Moc in the string or JSON serialization of the MOC
    /// recommendation, passing it to `sink` in pieces of at most `buflen`
    /// bytes.
    ///
    /// Each piece but the last ends after a space or comma, so that no value
    /// is split between pieces.
    /// [`get_moc_string`](Self::get_moc_string) gives the whole text as one
    /// string.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Smbuf`] if `buflen` is too small to hold a value after
    ///   the last space or comma.
    /// - [`ErrorCode::Bgmoc`] as for [`moc_length`](Self::moc_length).
    /// - Passes on the error returned by `sink`.
    ///
    /// Errors name `astGetMocString` as the operation that failed.
    // C: moc.c `astGetMocText`, which MocChan shares.
    pub fn get_moc_text(
        &self,
        json: bool,
        buflen: usize,
        sink: &mut dyn FnMut(&str) -> AstResult<()>,
    ) -> AstResult<()> {
        self.get_moc_text_for(json, buflen, sink, "astGetMocString")
    }

    /// [`get_moc_text`](Self::get_moc_text) with `method` naming the calling
    /// operation in error messages, as C's protected `astGetMocText` does.
    pub(crate) fn get_moc_text_for(
        &self,
        json: bool,
        buflen: usize,
        sink: &mut dyn FnMut(&str) -> AstResult<()>,
        method: &str,
    ) -> AstResult<()> {
        let norm = self.with_norm(method, |norm, _| norm.to_vec())?;
        let mut buf = vec![0_u8; buflen];
        let mut pw = 0_usize;
        let too_small = || {
            AstError::new(
                ErrorCode::Smbuf,
                format!("{method}(Moc): Supplied buffer length ({buflen}) is too small."),
            )
        };
        let flush = |sink: &mut dyn FnMut(&str) -> AstResult<()>, bytes: &[u8]| {
            sink(std::str::from_utf8(bytes).expect("MOC text is ASCII"))
        };
        // moc.c TOKEN_WRITE: append a token, and when the buffer fills,
        // pass on everything up to its last space or comma.
        let write = |token: &str,
                     buf: &mut Vec<u8>,
                     pw: &mut usize,
                     sink: &mut dyn FnMut(&str) -> AstResult<()>|
         -> AstResult<()> {
            let tok = token.as_bytes();
            let mut k = 0;
            while *pw < buflen && k < tok.len() {
                buf[*pw] = tok[k];
                *pw += 1;
                k += 1;
            }
            if *pw == buflen && k < tok.len() {
                let Some(pc) = buf[..*pw].iter().rposition(|&c| c == b' ' || c == b',') else {
                    return Err(too_small());
                };
                flush(sink, &buf[..=pc])?;
                buf.copy_within(pc + 1..*pw, 0);
                *pw -= pc + 1;
                while *pw < buflen && k < tok.len() {
                    buf[*pw] = tok[k];
                    *pw += 1;
                    k += 1;
                }
                if k < tok.len() {
                    return Err(too_small());
                }
            }
            Ok(())
        };

        let mut first = true;
        let mut order = -1;
        let mut npix_start = 0_i64;
        let mut npix_prev = 0_i64;
        let mut npix = 0_i64;
        for &nuniq in &norm {
            let (neworder, n) = decode_nuniq(nuniq);
            npix = n;
            if json {
                if neworder != order {
                    order = neworder;
                    let token = if first {
                        format!("{{\"{order}\":[{npix}")
                    } else {
                        format!("],\"{order}\":[{npix}")
                    };
                    first = false;
                    write(&token, &mut buf, &mut pw, sink)?;
                } else {
                    write(&format!(",{npix}"), &mut buf, &mut pw, sink)?;
                }
            } else {
                if neworder != order {
                    if npix_start < npix_prev {
                        write(&format!("-{npix_prev}"), &mut buf, &mut pw, sink)?;
                    }
                    order = neworder;
                    npix_start = npix;
                    let token = if first {
                        format!("{order}/{npix}")
                    } else {
                        format!(" {order}/{npix}")
                    };
                    first = false;
                    write(&token, &mut buf, &mut pw, sink)?;
                } else if npix > npix_prev + 1 {
                    if npix_start < npix_prev {
                        write(&format!("-{npix_prev}"), &mut buf, &mut pw, sink)?;
                    }
                    // The MOC recommendation separates the elements of a string
                    // MOC with spaces.
                    write(&format!(" {npix}"), &mut buf, &mut pw, sink)?;
                    npix_start = npix;
                }
                npix_prev = npix;
            }
        }
        if !first {
            if json {
                write("]", &mut buf, &mut pw, sink)?;
            } else if npix_start < npix {
                write(&format!("-{npix}"), &mut buf, &mut pw, sink)?;
            }
        }
        let maxorder = self.max_order();
        if order < maxorder {
            let token = match (json, first) {
                (true, true) => format!("{{\"{maxorder}\":[]"),
                (true, false) => format!(",\"{maxorder}\":[]"),
                (false, true) => format!("{maxorder}/"),
                (false, false) => format!(" {maxorder}/"),
            };
            first = false;
            write(&token, &mut buf, &mut pw, sink)?;
        }
        if json {
            write(if first { "{}" } else { "}" }, &mut buf, &mut pw, sink)?;
        }
        if pw > 0 {
            flush(sink, &buf[..pw])?;
        }
        Ok(())
    }
}

// ============================================================================
// Adding Regions and pixel masks
// ============================================================================

/// The cells found inside a region of interest at each order, as grid
/// coordinates in one HPX-like projection, with the Mapping from that
/// projection to HPX12 at each order (moc.c `CellList`).
struct CellList {
    maxorder: i32,
    maps: Vec<Option<DynMapping>>,
    ix: Vec<Vec<i64>>,
    iy: Vec<Vec<i64>>,
    /// Sorted, unique keys of the cells the region boundary passes through,
    /// indexed by order; empty for orders without a boundary search.
    bkey: Vec<Vec<i64>>,
    /// How many cells either side of a stored boundary cell the boundary may
    /// lie, indexed by order.
    brad: Vec<i32>,
    /// Whether `bkey` and `brad` have been filled in.
    boundary: bool,
    /// Whether the cells to collect are those outside the Region: the region
    /// of interest is then the set of points on the sky that the Region does
    /// not contain, as the cells of a Region that covers most of the sky are
    /// found (moc.c `outside`).
    outside: bool,
}

/// The positions, in the coordinates of the region of interest, that lie
/// in it.
type InsideTest<'a> = dyn Fn(&PointSet) -> AstResult<Vec<bool>> + 'a;

/// The indices of the sky axes in `frame`, the first the longitude axis of
/// a SkyFrame and the second its latitude (moc.c `FindSkyAxes`).
fn sky_axes(frame: &dyn Frame, method: &str, class: &str) -> AstResult<[usize; 2]> {
    let mut skyaxes = [None, None];
    for iax in 0..frame.naxes() {
        let (frm, pax) = frame.primary_frame(iax);
        if frm.as_any().is::<SkyFrame>() {
            skyaxes[usize::from(pax != 0)] = Some(iax);
        }
    }
    match skyaxes {
        [Some(a), Some(b)] => Ok([a, b]),
        _ => Err(AstError::new(
            ErrorCode::Nosky,
            format!(
                "{method}(Moc): The supplied {class} does not contain a pair of celestial \
                 coordinate axes."
            ),
        )),
    }
}

/// moc.c `FindSkyAxes` for a Region: the Region its sky axes span
/// (AST__BDSKY when those axes do not form a Region).
fn find_sky_axes_region(region: &dyn Region, method: &str) -> AstResult<DynRegion> {
    let class = super::class_name(region.as_any());
    let axes = sky_axes(region.get_region_frame().as_ref(), method, class)?;
    match super::pick_axes_region(region, &axes)? {
        super::PickedAxes::Region(r) => Ok(r),
        super::PickedAxes::Frame(_) => Err(AstError::new(
            ErrorCode::Bdsky,
            format!(
                "{method}(Moc): The region of sky described by the supplied {class} cannot be \
                 determined."
            ),
        )),
    }
}

/// moc.c `FindSkyAxes` for a FrameSet: a FrameSet whose current Frame holds
/// the sky axes of `wcs` and whose base Frame the base axes they depend on,
/// the base axes picked by the sky axes' indices as C picks them (AST__BDSKY
/// when the sky axes cannot be split from the others).
fn find_sky_axes_frameset(wcs: &FrameSet, method: &str) -> AstResult<FrameSet> {
    let axes = sky_axes(wcs.current(), method, "FrameSet")?;
    let one_based = [axes[0] + 1, axes[1] + 1];
    let mut inverted = wcs.clone();
    inverted.invert();
    match inverted.map_split(&one_based)? {
        Some((outs, mut map)) if map.nout() == 2 => {
            let (bfrm, _) = crate::frames::pick_axes(wcs.base(), &one_based)?;
            let mut result = FrameSet::new(bfrm);
            map.invert();
            let perm: Vec<i64> = outs.iter().map(|&a| a as i64 - 1).collect();
            if perm[0] != 0 {
                let pm = crate::mappings::PermMap::new(&perm, &perm, &[])?;
                map = Box::new(CmpMap::new(Box::new(pm), map, Composition::Series)?);
            }
            let (frm, _) = crate::frames::pick_axes(wcs.current(), &one_based)?;
            result.add_frame(FrameRef::Base, map, frm)?;
            Ok(result)
        }
        _ => Err(AstError::new(
            ErrorCode::Bdsky,
            format!(
                "{method}(Moc): The sky axes in the supplied WCS FrameSet cannot be split from \
                 the other axes."
            ),
        )),
    }
}

/// moc.c `GetPixelArea`: the area, in square arc-seconds, of the pixel at
/// the center of an array of `dims` pixels, from the distances to its
/// neighbors along each grid axis; bad if either distance is.
fn get_pixel_area(wcs: &FrameSet, dims: [usize; 2]) -> AstResult<f64> {
    let x0 = 0.5 * (dims[0] as f64 + 1.0);
    let y0 = 0.5 * (dims[1] as f64 + 1.0);
    let pts = PointSet::from_rows(
        [[x0, y0], [x0 + 1.0, y0], [x0, y0 + 1.0]]
            .iter()
            .map(|p| p.as_slice()),
    );
    let sky = wcs.transform(&pts, true)?;
    let d1 = Frame::distance(wcs, &sky.point(0), &sky.point(1))?;
    let d2 = Frame::distance(wcs, &sky.point(0), &sky.point(2))?;
    if is_bad(d1) || is_bad(d2) {
        return Ok(BAD_VALUE);
    }
    let scale = (180.0 / DPI) * 3600.0;
    Ok((d1 * scale) * (d2 * scale))
}

/// The Mapping from grid coordinates at each order from `minorder` to
/// `maxorder` in an HPX-like projection to the coordinates `top` gives at
/// `maxorder`: each lower order's grid divided into four of the next, by a
/// WinMap ahead of the Mapping for the order above (the loop moc.c
/// `AddRegion` and `AddPixelMask<X>` share).
fn order_maps(top: DynMapping, maxorder: i32, minorder: i32) -> AstResult<Vec<Option<DynMapping>>> {
    let incmap =
        crate::mappings::WinMap::from_corners(&[0.5, 0.5], &[1.5, 1.5], &[0.5, 0.5], &[2.5, 2.5])?;
    let mut maps: Vec<Option<DynMapping>> = vec![None; (maxorder + 1) as usize];
    let mut map = top;
    for i in (0..=maxorder).rev() {
        if i >= minorder {
            maps[i as usize] = Some(map.simplify()?);
            map = Box::new(CmpMap::new(
                Box::new(incmap.clone()),
                map,
                Composition::Series,
            )?);
        }
    }
    Ok(maps)
}

/// The grid bounds at `maxorder`, `[lx, ly, ux, uy]`, taken to `minorder`
/// and rounded to the nearest cell.
// C: the step moc.c `AddRegion` and `AddPixelMask<X>` share.
fn bounds_at_minorder(
    maps: &[Option<DynMapping>],
    maxorder: i32,
    minorder: i32,
    b: [i64; 4],
    method: &str,
) -> AstResult<[i64; 4]> {
    let top = maps[maxorder as usize]
        .as_ref()
        .expect("map at maxorder")
        .clone_box();
    let mut low = maps[minorder as usize]
        .as_ref()
        .expect("map at minorder")
        .clone_box();
    low.invert();
    let map: DynMapping = Box::new(CmpMap::new(top, low, Composition::Series)?);
    let map = map.simplify()?;
    let pts = PointSet::from_rows(
        [[b[0] as f64, b[1] as f64], [b[2] as f64, b[3] as f64]]
            .iter()
            .map(|p| p.as_slice()),
    );
    let out = map.transform(&pts, true)?;
    Ok([
        grid_index(out.point(0)[0], method)?,
        grid_index(out.point(0)[1], method)?,
        grid_index(out.point(1)[0], method)?,
        grid_index(out.point(1)[1], method)?,
    ])
}

/// The grid bounds `[lx, ly, ux, uy]` widened by a safety margin of one cell
/// on each side.
fn widen_by_one_cell(b: [i64; 4], method: &str) -> AstResult<[i64; 4]> {
    let widened = [
        b[0].checked_sub(1),
        b[1].checked_sub(1),
        b[2].checked_add(1),
        b[3].checked_add(1),
    ];
    match widened {
        [Some(lx), Some(ly), Some(ux), Some(uy)] => Ok([lx, ly, ux, uy]),
        _ => Err(AstError::new(
            ErrorCode::Nodef,
            format!("{method}(Moc): The bounding box cannot be mapped to HEALPix grid indices."),
        )),
    }
}

/// Whether `region` extends beyond a box of grid cells that holds the whole
/// of its boundary with a margin of at least one cell.
///
/// `map` takes the grid coordinates in which the box is defined to the
/// Frame `region` is defined in, and `lbnd` and `ubnd` are the one-based
/// indices of the first and last cells of the box on each axis.
/// Since no part of the boundary is outside the box, each connected part of
/// the sky outside the box is either all inside or all outside the Region,
/// and each such part adjoins the box.
/// So the Region extends beyond the box if, and only if, it contains
/// positions in the ring of cells around the box.
/// Each cell of the ring is tested at its corners, the centers of its edges
/// and its center.
// C: moc.c RegionBeyondBox
fn region_beyond_box(
    region: &dyn Region,
    map: &dyn Mapping,
    lbnd: [i64; 2],
    ubnd: [i64; 2],
) -> AstResult<bool> {
    // The test points are spaced half a cell apart.
    // In units of half a cell, the outer edge of the box is at 2*lbnd - 1
    // and 2*ubnd + 1, and the outer edge of the ring is one cell further out.
    let ilo = 2 * lbnd[0] - 3;
    let ihi = 2 * ubnd[0] + 3;
    let jlo = 2 * lbnd[1] - 3;
    let jhi = 2 * ubnd[1] + 3;

    // The test points are those on or outside the outer edge of the box:
    // three complete rows below the box and three above it, and three points
    // at each end of each of the rows between.
    let npoint = 6 * (ihi - ilo + 1) + 6 * (jhi - jlo - 5);
    let mut pts = PointSet::zeros(npoint as usize, 2);
    let mut k = 0;
    for j in jlo..=jhi {
        let mut i = ilo;
        while i <= ihi {
            if j < jlo + 3 || j > jhi - 3 || i < ilo + 3 || i > ihi - 3 {
                let mut p = pts.point_mut(k);
                p[0] = 0.5 * i as f64;
                p[1] = 0.5 * j as f64;
                k += 1;
            } else {
                // C: skip the interior of the row.
                i = ihi - 3;
            }
            i += 1;
        }
    }

    // Transform them into the Frame of the Region, and then use the Region
    // to set bad those that are outside it.
    // A test point that is not on the sky is already bad.
    let sky = map.transform(&pts, true)?;
    let masked = region.transform(&sky, true)?;
    Ok((0..masked.npoint()).any(|i| !is_bad(masked.point(i)[0])))
}

/// The offset added to each grid index when packing it into a cell key, so
/// that the packed halves are non-negative.
// C: moc.c KEYBIAS (354)
const KEYBIAS: i64 = 1 << 30;

/// Packs the grid indices of a cell into one sortable key.
// C: moc.c CellKey (3488)
fn cell_key(ix: i64, iy: i64) -> i64 {
    ((iy + KEYBIAS) << 32) | (ix + KEYBIAS)
}

/// The grid index on one axis of the parent of a cell, given the index of
/// the cell one order finer (children of `ix` are `2*ix - 1 + a`).
// C: moc.c ParentIndex (7740)
fn parent_index(g: i64) -> i64 {
    let h = g + 1;
    if h >= 0 { h / 2 } else { -((-h + 1) / 2) }
}

/// Records, for each order from `maxorder - 1` down to `minorder`, the cells
/// that hold a point of the boundary mesh (given in grid coordinates at
/// `maxorder`) or are ancestors of such cells, and the dilation radius within
/// which the boundary may lie. `spacing` is the mean distance between mesh
/// points in grid units at `maxorder`.
// C: moc.c BoundaryKeys (3234)
fn boundary_keys(clist: &mut CellList, mesh: &PointSet, minorder: i32, spacing: f64) {
    if mesh.npoint() < 1 {
        return;
    }
    let (px, py) = (mesh.axis(0), mesh.axis(1));
    // A bad or NaN coordinate would saturate the conversion to an integer.
    // The mesh never holds one, because `boundary_mesh` rejects a mesh with
    // a bad point before this runs; the C does not check either.
    let mut src: Vec<i64> = px
        .iter()
        .zip(py)
        .map(|(&x, &y)| cell_key((x + 0.5).floor() as i64, (y + 0.5).floor() as i64))
        .collect();
    for order in (minorder..clist.maxorder).rev() {
        let mut next: Vec<i64> = src
            .iter()
            .map(|&k| {
                let gx = parent_index((k & 0xFFFF_FFFF) - KEYBIAS);
                let gy = parent_index((k >> 32) - KEYBIAS);
                cell_key(gx, gy)
            })
            .collect();
        next.sort_unstable();
        next.dedup();
        let side = (1_i64 << (clist.maxorder - order)) as f64;
        clist.brad[order as usize] = ((spacing / side).ceil() as i32).max(1);
        clist.bkey[order as usize] = next.clone();
        src = next;
    }
    clist.boundary = true;
}

/// True if the boundary may pass through the cell `(ix, iy)` at `order`:
/// the cell or one within `brad` cells of it on both axes holds a boundary
/// mesh point.
// C: moc.c InBoundary (6140)
fn in_boundary(clist: &CellList, order: i32, ix: i64, iy: i64) -> bool {
    let keys = &clist.bkey[order as usize];
    if keys.is_empty() {
        return false;
    }
    let rad = i64::from(clist.brad[order as usize]);
    (-rad..=rad)
        .any(|dy| (-rad..=rad).any(|dx| keys.binary_search(&cell_key(ix + dx, iy + dy)).is_ok()))
}

/// The largest number of points in the boundary mesh that finds the cells
/// the boundary of a Region passes through. A longer boundary is sampled
/// more coarsely, and the search widens its margin to match.
// C: moc.c MESHMAX (349), 2^21.
const MESHMAX: usize = 2_097_152;

/// The length of the closed boundary traced by a 2-D mesh: the sum of the
/// distances between neighboring points, including the distance from the
/// last point back to the first. `None` for an empty mesh or one holding a
/// bad point.
///
/// A mesh of a Region on the sky jumps in grid coordinates where
/// neighboring points fall on opposite sides of a seam of the projection,
/// so the sum is an upper limit on the length of the boundary in the grid.
// C: moc.c MeshLength (7068); `None` is C's AST__BAD. `is_bad` also takes a
// NaN coordinate as bad, which C's meshes never hold.
fn mesh_length(mesh: &PointSet) -> Option<f64> {
    let np = mesh.npoint();
    if np < 1 {
        return None;
    }
    let (px, py) = (mesh.axis(0), mesh.axis(1));
    let mut result = 0.0;
    for ip in 0..np {
        if is_bad(px[ip]) || is_bad(py[ip]) {
            return None;
        }
        let jp = if ip + 1 < np { ip + 1 } else { 0 };
        let dx = px[jp] - px[ip];
        let dy = py[jp] - py[ip];
        result += crate::math::sqrt(dx * dx + dy * dy);
    }
    Some(result)
}

/// Walk the leaves of `region` through the two components of each
/// CmpRegion, raising `length` to the longest leaf boundary and `spacing`
/// to the coarsest Moc mesh, both in grid units at order `maxorder`.
///
/// `map` goes from the current Frame of `region` to the grid, or is `None`
/// when that Frame is the grid. A CmpRegion holds its components in its
/// base Frame, so they are given its base to current Mapping followed by
/// `map`. A Moc leaf is not measured, since its mesh holds the corners of
/// its boundary cells at its own MaxOrder whatever its MeshSize: when its
/// MaxOrder is set, the size of one of its cells in grid units raises
/// `spacing`. A PointList leaf has no boundary and contributes nothing.
/// Any other leaf contributes the length of its mesh in the grid.
///
/// Returns `false` when a leaf has no measurable mesh.
// C: moc.c MeshScale (7139). C's class tests run in the order
// astIsACmpRegion, astIsAMoc, astIsAPointList, as the downcasts here do.
// C's `if( !astOK ) result = 0` is the `?` that passes the error on.
fn mesh_scale(
    region: &dyn Region,
    map: Option<&dyn Mapping>,
    maxorder: i32,
    length: &mut f64,
    spacing: &mut f64,
) -> AstResult<bool> {
    if let Some(cmp) = region.as_any().downcast_ref::<CmpRegion>() {
        // C: astRegMapping, the simplified base to current Mapping.
        let regmap = region
            .get_region_frameset()
            .mapping(FrameRef::Base, FrameRef::Current)?
            .simplify()?;
        let cmap: DynMapping = match map {
            None => regmap,
            Some(map) => {
                let smap = regmap.simplify()?;
                if smap.as_any().is::<UnitMap>() {
                    map.clone_box()
                } else {
                    Box::new(CmpMap::new(smap, map.clone_box(), Composition::Series)?)
                }
            }
        };
        Ok(mesh_scale(
            cmp.region1(),
            Some(cmap.as_ref()),
            maxorder,
            length,
            spacing,
        )? && mesh_scale(
            cmp.region2(),
            Some(cmap.as_ref()),
            maxorder,
            length,
            spacing,
        )?)
    } else if let Some(moc) = region.as_any().downcast_ref::<Moc>() {
        if moc.test_max_order() {
            let leafsp = crate::math::powi(2.0, maxorder - moc.max_order());
            if leafsp > *spacing {
                *spacing = leafsp;
            }
        }
        Ok(true)
    } else if region.as_any().is::<PointList>() {
        Ok(true)
    } else {
        let mut mesh = region.reg_mesh()?;
        if let Some(map) = map {
            mesh = map.transform(&mesh, true)?;
        }
        match mesh_length(&mesh) {
            Some(leaflen) => {
                if leaflen > *length {
                    *length = leaflen;
                }
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

/// A mesh of points along the boundary of `region`, whose current Frame is
/// the grid of an HPX-like projection at order `maxorder`, with the largest
/// spacing between its points in grid units.
///
/// The MeshSize of `region` is set so that neighboring points are about one
/// grid unit apart along the longest leaf boundary, between 200 and
/// [`MESHMAX`] points. The spacing returned is the larger of the mean gap
/// along that boundary and the spacing of the mesh of any Moc leaf.
///
/// `None` if the Region has no usable mesh: an empty mesh, a mesh with a
/// bad point, or an error while finding it.
// C: moc.c BoundaryMesh (3365). C runs with error reporting off and clears
// the status on failure, so a Region with no usable mesh is left to the
// caller rather than being an error; the errors of the Region calls here
// are discarded and give `None` for the same reason.
fn boundary_mesh(region: &mut dyn Region, maxorder: i32) -> Option<(PointSet, f64)> {
    let mut length = 0.0;
    let mut mocspacing = 0.0;
    if !mesh_scale(region, None, maxorder, &mut length, &mut mocspacing).ok()? {
        return None;
    }
    // C: the 200-point floor and MESHMAX ceiling of BoundaryMesh.
    let meshsize = if length > MESHMAX as f64 {
        MESHMAX
    } else if length < 200.0 {
        200
    } else {
        length.ceil() as usize
    };
    region.set_mesh_size(meshsize);
    let result = region.reg_mesh().ok()?;
    mesh_length(&result)?;
    let mut spacing = length / meshsize as f64;
    if mocspacing > spacing {
        spacing = mocspacing;
    }
    Some((result, spacing))
}

/// `v` rounded to a grid index. C converts with `(AstDim)round(v)`, which
/// is undefined for a bad value or one beyond the index range, so either is
/// reported as AST__NODEF.
fn grid_index(v: f64, method: &str) -> AstResult<i64> {
    let r = v.round();
    // i64::MAX is not representable; 2^63 is the first value beyond the range.
    let index = (!is_bad(r) && r >= i64::MIN as f64 && r < i64::MAX as f64).then_some(r as i64);
    index.ok_or_else(|| {
        AstError::new(
            ErrorCode::Nodef,
            format!("{method}(Moc): The bounding box cannot be mapped to HEALPix grid indices."),
        )
    })
}

impl Moc {
    /// Combine a Region with the Moc.
    ///
    /// `region` must be defined in a [`SkyFrame`], or in a
    /// [`CmpFrame`](crate::frames::CmpFrame) holding one; only its sky axes
    /// are used, and it is converted to ICRS before being combined.
    /// `cmode` says how the two are combined:
    ///
    /// - [`CmpOperator::And`]: the intersection of the Moc and the Region.
    /// - [`CmpOperator::Or`]: their union.
    /// - [`CmpOperator::Xor`]: their exclusive disjunction.
    ///
    /// The Moc is taken as not negated, whatever its
    /// [Negated](Region::is_negated) attribute; a negated `region` is
    /// combined as the outside of its area.
    /// A cell whose center lies on the boundary of `region` is included if
    /// `region` is [closed](Region::is_closed), whether or not it is negated:
    /// a closed Region and its negation both contain their boundary, and an
    /// open Region and its negation neither.
    ///
    /// A Moc is combined cell for cell, taken to this Moc's MaxOrder.
    /// For any other Region the cells inside it are found by a search: a
    /// grid of the HEALPix cells at [MinOrder](Self::min_order) is placed
    /// over the Region's bounding box.
    /// The boundary of the Region is traced by a mesh of points about one
    /// cell apart at [MaxOrder](Self::max_order), and each cell of the grid
    /// that the boundary passes through or near is divided into its four
    /// cells at the next order, and so on down to MaxOrder.
    /// Every other cell lies wholly inside or wholly outside the Region, and
    /// is included or left out as its center is inside the Region or not.
    /// At MaxOrder a cell is included if its center is inside the Region.
    ///
    /// The Moc therefore holds the cells at MaxOrder whose centers are
    /// inside the Region, whatever the value of MinOrder: no hole in the
    /// Region, or island of it, is missed, however small.
    /// MinOrder changes only the time taken; a value at or above MaxOrder
    /// tests every cell of the bounding box at its center, which is slow
    /// and gives the same cells.
    ///
    /// A Region whose boundary cannot be traced by a mesh (a
    /// [`NullRegion`](crate::regions::NullRegion), an
    /// [`Interval`](crate::regions::Interval) unbounded on an axis, or any
    /// Region whose boundary mesh has a bad point) is searched instead as
    /// [`add_pixel_mask`](Self::add_pixel_mask) searches a pixel mask, by
    /// testing nine points in each cell of the grid, and may then miss a
    /// hole or island smaller than a cell at MinOrder.
    ///
    /// If MinOrder has not been set, the initial grid starts at a lower order
    /// than the default MinOrder if the bounding box of the Region would
    /// otherwise hold more than about 260000 cells, since the time and memory
    /// needed grow with the number of cells in the initial grid.
    /// Set MinOrder to prevent this.
    ///
    /// If MaxOrder is not set, it is set as its documentation describes.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Nosky`] if the Region's Frame has no pair of sky axes.
    /// - [`ErrorCode::Bdsky`] if the part of the Region on its sky axes
    ///   cannot be found.
    /// - [`ErrorCode::Nocnv`] if the Region's sky coordinates cannot be
    ///   converted to ICRS, as for a SkyFrame whose System is Unknown.
    /// - [`ErrorCode::Nodef`] if the Region cannot be mapped to the HEALPix
    ///   grid.
    /// - [`ErrorCode::Invar`] if MaxOrder is not set and the order it would
    ///   be set to is outside the range 0 to [`MOC_MAX_ORDER`].
    /// - [`ErrorCode::Bgmoc`] if the normalized Moc would have too many
    ///   cells.
    /// - Passes on the errors of mapping and testing the Region.
    #[doc(alias = "astAddRegion")]
    pub fn add_region(&mut self, cmode: CmpOperator, region: &dyn Region) -> AstResult<()> {
        if let Some(that) = region.as_any().downcast_ref::<Moc>() {
            return self.add_moc(cmode, that);
        }
        let method = "astAddRegion";
        let mut picked = find_sky_axes_region(region, method)?;
        // The Negated flag is recorded and cleared so that `region_beyond_box`
        // and the boundary mesh see the un-negated Region; it is reinstated
        // on the mapped Region before its cells are found.
        let negated = picked.is_negated();
        picked.clear_negated();

        // The bounding box of the Region in each projection is found from its
        // mesh, so a coarse mesh set by the caller would give a box that
        // misses part of the Region; use at least the default density.
        // `picked` is a private copy, so the caller's MeshSize is unchanged.
        // C: moc.c AddRegion, the floor of 200 on MeshSize.
        if picked.mesh_size() < 200 {
            picked.clear_mesh_size();
        }

        let mut maxorder = if self.test_max_order() {
            self.max_order()
        } else {
            let (_, radius) = picked.get_region_disc()?;
            let order = res_to_order(0.001 * radius * (180.0 / DPI) * 3600.0);
            self.store_max_order(order)?;
            order
        };
        let mut minorder = self.min_order();
        // A starting order at or above MaxOrder tests every cell of the
        // bounding box at its center, at order `minorder`; the search runs at
        // that order and the cells are taken back to the Moc's own MaxOrder
        // by `oversample` orders.
        let mut oversample = 0;
        if minorder >= maxorder {
            oversample = minorder - maxorder;
            maxorder = minorder;
        }

        let picked_frame = picked.get_region_frame();
        let mut fs = hpx12_frameset(maxorder)?;
        let gridframe = fs.base().snapshot();
        fs.invert();
        // There is no conversion if the Region's sky axes cannot be converted
        // to ICRS, as for a SkyFrame whose System is Unknown.
        let Some(fsconv) = crate::frames::find_frame::convert(picked_frame.as_ref(), &fs, &[])?
        else {
            return Err(AstError::new(
                ErrorCode::Nocnv,
                format!(
                    "{method}(Moc): Cannot find a Mapping from the coordinate system of the \
                     supplied {} (System={}) to ICRS.",
                    super::class_name(region.as_any()),
                    picked_frame.system_string()?.unwrap_or_default()
                ),
            ));
        };
        let reg2hpx12 = fsconv.mapping(FrameRef::Base, FrameRef::Current)?;

        // The HPX-like projection in which the Region's bounding box covers
        // the fewest cells.
        let mut best: Option<(usize, [i64; 4], DynRegion)> = None;
        let mut npix_min = 0_i64;
        for (iproj, proj) in XPH_PROJECTIONS.iter().enumerate() {
            let mut xph = XphMap::new(maxorder as u32, *proj);
            xph.invert();
            let reg2proj = CmpMap::new(reg2hpx12.clone_box(), Box::new(xph), Composition::Series)?;
            let mapped = match picked.reg_map_region(&reg2proj, gridframe.as_ref()) {
                Ok(m) => m,
                Err(e) if e.code() == ErrorCode::Nodef => continue,
                Err(e) => return Err(e),
            };
            let (glbnd, gubnd) = mapped.get_region_bounds()?;
            let dnpix = (gubnd[0] - glbnd[0] + 1.0) * (gubnd[1] - glbnd[1] + 1.0);
            let npix: i64 = if dnpix < 1.0e18 {
                dnpix as i64
            } else {
                1_000_000_000_000_000_000
            };
            if iproj == 0 || npix < npix_min {
                let d0 = 0.05 * (gubnd[0] - glbnd[0] + 1.0);
                let d1 = 0.05 * (gubnd[1] - glbnd[1] + 1.0);
                let b = [
                    (glbnd[0] + HALF - d0) as i64,
                    (glbnd[1] + HALF - d1) as i64,
                    (gubnd[0] + HALF + d0) as i64,
                    (gubnd[1] + HALF + d1) as i64,
                ];
                npix_min = npix;
                best = Some((iproj, b, mapped));
            }
        }
        let Some((iproj_min, b, mut mapped_min)) = best else {
            return Err(AstError::new(
                ErrorCode::Nodef,
                format!(
                    "{method}(Moc): The supplied {} cannot be mapped to HEALPix coordinates.",
                    super::class_name(region.as_any())
                ),
            ));
        };

        // If MinOrder has not been set, the initial grid may not hold more
        // than MAXBOX cells, since the time and memory used are in proportion
        // to the number of cells in it.
        // The bounding box has a quarter as many cells at each lower order.
        // C: moc.c AddRegion, the MAXBOX loop.
        if !self.test_min_order() {
            while minorder > 0 && npix_min > (MAXBOX << (2 * (maxorder - minorder))) {
                minorder -= 1;
            }
        }

        let maps = order_maps(Box::new(UnitMap::new(2)?), maxorder, minorder)?;
        // If the search starts below maxorder, take the bounding box to the
        // starting order; otherwise it is already there.
        // Either way, add a one cell safety margin.
        let b = if minorder < maxorder {
            bounds_at_minorder(&maps, maxorder, minorder, b, method)?
        } else {
            b
        };
        let b = widen_by_one_cell(b, method)?;
        // The box bounds the boundary of the Region, and so bounds the
        // un-negated Region only if that is the area inside its boundary.
        // A Region that covers more than about half the sky can instead be
        // the area outside its boundary in the chosen projection, and then
        // extends beyond the box. The Region as supplied is bounded by the
        // box if it is not negated and does not extend beyond the box, or if
        // it is negated and the un-negated Region does extend beyond the box.
        // Otherwise the area that the Region does not contain is bounded by
        // the box, so look instead for the cells of that area and negate the
        // result.
        // C: moc.c AddRegion, the RegionBeyondBox call.
        let mut complement = negated;
        if region_beyond_box(
            mapped_min.as_ref(),
            maps[minorder as usize]
                .as_ref()
                .expect("map at minorder")
                .as_ref(),
            [b[0], b[1]],
            [b[2], b[3]],
        )? {
            complement = !complement;
        }
        // If the search starts below maxorder, find the cells the boundary of
        // the Region passes through from a mesh along it. Those cells are
        // subdivided without being tested and every other cell is decided
        // from its center, so no feature smaller than a cell of the initial
        // grid is missed. A Region with no usable mesh is searched by testing
        // nine points in each cell instead.
        // C: moc.c AddRegion, the BoundaryMesh and BoundaryKeys calls.
        let boundary = (minorder < maxorder)
            .then(|| boundary_mesh(mapped_min.as_mut(), maxorder))
            .flatten();
        // Reinstate the Negated flag on the mapped Region, so that the cells
        // are tested against the Region as supplied. To find the cells of the
        // area that the Region does not contain, `put_cell` collects the
        // cells whose test points the Region does not contain. Testing
        // against the negation of the Region instead would give a different
        // result for points on the boundary, since Closed applies to a
        // negated Region too: a point on the boundary of a closed Region is
        // inside both the Region and its negation.
        mapped_min.set_negated(negated);
        let test = |pts: &PointSet| -> AstResult<Vec<bool>> {
            let out = mapped_min.transform(pts, true)?;
            Ok((0..out.npoint())
                .map(|i| !is_bad(out.point(i)[0]))
                .collect())
        };
        self.fill_cells(
            &maps,
            maxorder,
            minorder,
            oversample,
            iproj_min,
            b,
            &test,
            complement,
            cmode,
            method,
            boundary.as_ref(),
        )
    }

    /// moc.c `AddRegion` for a Moc: its ranges, taken to this Moc's
    /// MaxOrder, combined with this Moc's, negated if it is.
    fn add_moc(&mut self, cmode: CmpOperator, that: &Moc) -> AstResult<()> {
        if that.range.is_empty() {
            if cmode == CmpOperator::And {
                self.range.clear();
                self.clear_cache();
            }
            return Ok(());
        }
        let that_order = that.max_order();
        let maxorder = if self.test_max_order() {
            self.max_order()
        } else {
            self.store_max_order(that_order)?;
            that_order
        };
        let nold = self.nrange();
        let shift = 2 * (maxorder - that_order);
        for r in that.range.chunks(2) {
            let (ilow, ihigh) = if shift > 0 {
                (r[0] << shift, ((r[1] + 1) << shift) - 1)
            } else {
                (r[0] >> -shift, r[1] >> -shift)
            };
            self.range.extend([ilow, ihigh]);
        }
        self.moc_norm(that.is_negated(), cmode, nold, maxorder, "astAddRegion")
    }

    /// Combine the pixels of a 2-dimensional array that pass a test with
    /// the Moc.
    ///
    /// A pixel is selected if its value compares with `value` as `oper`
    /// says and, if `bad` is given, its value is not `bad`; a pixel with the
    /// `bad` value is never selected.
    /// `array` holds the pixels, the index of the first axis varying
    /// fastest, and `dims` gives the length of each axis.
    /// `cmode` says how the Moc and the selected pixels are combined:
    ///
    /// - [`CmpOperator::And`]: the intersection of the Moc and the selected
    ///   pixels.
    /// - [`CmpOperator::Or`]: their union.
    /// - [`CmpOperator::Xor`]: their exclusive disjunction.
    ///
    /// `wcs` describes the coordinates of the array.
    /// Its base Frame gives grid coordinates, in which the first pixel is
    /// centered at (1, 1, …) and pixel centers are 1 apart, and has as many
    /// axes as its current Frame, which must be a [`SkyFrame`] or a
    /// [`CmpFrame`](crate::frames::CmpFrame) holding one.
    /// `array` is the 2-dimensional slice of the grid spanned by the grid
    /// axes on which the sky axes depend.
    ///
    /// The cells inside the selected pixels are found by a search: a grid
    /// of the HEALPix cells at [MinOrder](Self::min_order) is placed over
    /// the bounding box of the pixel array, and each cell is tested at nine
    /// points (its corners, the centers of its edges and its center).
    /// A cell with all nine inside the selected pixels is taken to be
    /// inside, and one with none inside to be outside; a cell with some of
    /// each is divided into its four cells at the next order, which are
    /// tested in the same way.
    /// At [MaxOrder](Self::max_order) a cell is tested only at its center,
    /// and is inside if that is.
    /// So a hole in the selected area, or an island of it, smaller than a
    /// cell at MinOrder may be missed.
    /// If MinOrder is not below MaxOrder, the search goes down to MinOrder,
    /// and the cells it finds are taken to MaxOrder.
    ///
    /// If MinOrder has not been set, the initial grid starts at a lower order
    /// than the default MinOrder if the bounding box of the pixel array would
    /// otherwise hold more than about 260000 cells, since the time and memory
    /// needed grow with the number of cells in the initial grid.
    /// Set MinOrder to prevent this.
    ///
    /// If [MaxOrder](Self::max_order) is not set, it is set as its
    /// documentation describes.
    /// If no pixel passes the comparison with `value`,
    /// [`CmpOperator::And`] empties the Moc and the others leave it
    /// unchanged.
    ///
    /// # Errors
    ///
    /// - [`ErrorCode::Invar`] if a dimension is zero, `array` holds fewer
    ///   values than `dims` needs, or MaxOrder is not set and the order it
    ///   would be set to is outside the range 0 to [`MOC_MAX_ORDER`].
    /// - [`ErrorCode::Nosky`] if the current Frame of `wcs` has no pair of
    ///   sky axes.
    /// - [`ErrorCode::Bdsky`] if the sky axes cannot be split from the other
    ///   axes.
    /// - [`ErrorCode::Nocnv`] if the sky coordinates of `wcs` cannot be
    ///   converted to ICRS, as for a SkyFrame whose System is Unknown.
    /// - [`ErrorCode::Nodef`] if the array cannot be mapped to the HEALPix
    ///   grid.
    /// - [`ErrorCode::Bgmoc`] if the normalized Moc would have too many
    ///   cells.
    /// - Passes on the errors of transforming positions through `wcs`.
    ///
    /// # See also
    ///
    /// `astAddPixelMask<X>`, one function per data type, where `T` chooses
    /// the type here; the `AST__USEBAD` flag and `badval` argument are
    /// `bad`.
    #[doc(alias = "astAddPixelMask")]
    #[allow(clippy::too_many_arguments)]
    pub fn add_pixel_mask<T: PixelValue>(
        &mut self,
        cmode: CmpOperator,
        wcs: &FrameSet,
        value: T,
        oper: PixelOper,
        bad: Option<T>,
        array: &[T],
        dims: [usize; 2],
    ) -> AstResult<()> {
        let method = format!("astAddPixelMask{}", T::CODE);
        if dims[0] < 1 || dims[1] < 1 {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "{method}(Moc): Invalid values ({},{}) supplied for parameter 'dims'.",
                    dims[0], dims[1]
                ),
            ));
        }
        if array.len() < dims[0] * dims[1] {
            return Err(AstError::new(
                ErrorCode::Invar,
                format!(
                    "{method}(Moc): The array has {} values, fewer than the {} its dimensions \
                     need.",
                    array.len(),
                    dims[0] * dims[1]
                ),
            ));
        }
        let mut picked = find_sky_axes_frameset(wcs, &method)?;

        let mut maxorder = if self.test_max_order() {
            self.max_order()
        } else {
            let pixarea = get_pixel_area(&picked, dims)?;
            let res = crate::math::sqrt(0.25 * pixarea);
            let mut order = res_to_order(res);
            let res = order_to_res(order);
            if res * res > 0.25 * pixarea {
                order += 1;
            }
            self.store_max_order(order)?;
            order
        };
        let mut minorder = self.min_order();
        let mut oversample = 0;
        if minorder >= maxorder {
            oversample = minorder - maxorder;
            maxorder = minorder;
            minorder = maxorder - 1;
        }
        // A maximum order of zero leaves no lower order at which to start, so
        // start at order zero.
        // Each of the twelve cells is then tested only at its center.
        if minorder < 0 {
            minorder = 0;
        }
        picked.invert();

        // The grid bounds of the selected pixels (GetSelectionBounds<Oper><X>).
        let passes = |v: T| pixel_passes(v, value, oper);
        let (mut lx, mut hx, mut ly, mut hy) = (i64::MAX, -i64::MAX, i64::MAX, -i64::MAX);
        for iy in 1..=dims[1] {
            for ix in 1..=dims[0] {
                if passes(array[(ix - 1) + (iy - 1) * dims[0]]) {
                    let (x, y) = (ix as i64, iy as i64);
                    lx = lx.min(x);
                    hx = hx.max(x);
                    ly = ly.min(y);
                    hy = hy.max(y);
                }
            }
        }
        if !(lx <= hx && ly <= hy) {
            if cmode == CmpOperator::And {
                self.range.clear();
                self.clear_cache();
            }
            return Ok(());
        }

        let mut fs = hpx12_frameset(maxorder)?;
        fs.invert();
        // The Mapping from the array's grid coordinates to HPX12 grid
        // coordinates is the Mapping from grid coordinates to the sky Frame
        // of the picked axes followed by the conversion from that sky Frame
        // to the HPX12 grid. The conversion is sought from the sky Frame
        // alone: sought from the whole FrameSet, a sky Frame that cannot be
        // converted to ICRS (a SkyFrame whose System is Unknown, for
        // instance) would leave the two grid Frames to be aligned instead.
        let skyfrm = picked.base();
        let Some(fsconv) = crate::frames::find_frame::convert(skyfrm, &fs, &[])? else {
            return Err(AstError::new(
                ErrorCode::Nocnv,
                format!(
                    "{method}(Moc): Cannot find a Mapping from the celestial coordinate system \
                     of the supplied FrameSet (System={}) to ICRS.",
                    skyfrm.system_string()?.unwrap_or_default()
                ),
            ));
        };
        let sky2hpx12 = fsconv.mapping(FrameRef::Base, FrameRef::Current)?;
        let grid2sky = picked.mapping(FrameRef::Current, FrameRef::Base)?;
        let tmap: DynMapping = Box::new(CmpMap::new(grid2sky, sky2hpx12, Composition::Series)?);
        let array2hpx12 = tmap.simplify()?;

        let mut best: Option<(usize, [i64; 4], DynMapping)> = None;
        let mut npix_min = 0_i64;
        let lbnd_in = [lx as f64 - HALF, ly as f64 - HALF];
        let ubnd_in = [hx as f64 + HALF, hy as f64 + HALF];
        for (iproj, proj) in XPH_PROJECTIONS.iter().enumerate() {
            let mut xph = XphMap::new(maxorder as u32, *proj);
            xph.invert();
            let array2proj =
                CmpMap::new(array2hpx12.clone_box(), Box::new(xph), Composition::Series)?;
            let bx = array2proj.map_box(&lbnd_in, &ubnd_in, true, 1)?;
            let by = array2proj.map_box(&lbnd_in, &ubnd_in, true, 2)?;
            let (glbnd, gubnd) = ([bx.lbnd_out, by.lbnd_out], [bx.ubnd_out, by.ubnd_out]);
            let npix = ((gubnd[0] - glbnd[0] + 1.0) * (gubnd[1] - glbnd[1] + 1.0)) as i64;
            if iproj == 0 || npix < npix_min {
                let d0 = 0.05 * (gubnd[0] - glbnd[0] + 1.0);
                let d1 = 0.05 * (gubnd[1] - glbnd[1] + 1.0);
                let b = [
                    (glbnd[0] - d0) as i64,
                    (glbnd[1] - d1) as i64,
                    (gubnd[0] + d0) as i64,
                    (gubnd[1] + d1) as i64,
                ];
                npix_min = npix;
                best = Some((iproj, b, Box::new(array2proj)));
            }
        }
        let (iproj_min, b, mut array2proj_min) = best.expect("four projections tried");

        // If MinOrder has not been set, the initial grid may not hold more
        // than MAXBOX cells, since the time and memory used are in proportion
        // to the number of cells in it.
        // The bounding box has a quarter as many cells at each lower order.
        // C: moc.c AddPixelMask<X>, the MAXBOX loop.
        if !self.test_min_order() {
            while minorder > 0 && npix_min > (MAXBOX << (2 * (maxorder - minorder))) {
                minorder -= 1;
            }
        }
        array2proj_min.invert();
        let maps = order_maps(array2proj_min, maxorder, minorder)?;
        let b = widen_by_one_cell(
            bounds_at_minorder(&maps, maxorder, minorder, b, &method)?,
            &method,
        )?;
        let (nx, ny) = (dims[0] as i64, dims[1] as i64);
        let test = |pts: &PointSet| -> AstResult<Vec<bool>> {
            Ok((0..pts.npoint())
                .map(|i| {
                    let p = pts.point(i);
                    if is_bad(p[0]) || is_bad(p[1]) {
                        return false;
                    }
                    let ix = p[0].round() as i64;
                    let iy = p[1].round() as i64;
                    if ix > 0 && ix <= nx && iy > 0 && iy <= ny {
                        let v = array[((ix - 1) + (iy - 1) * nx) as usize];
                        bad.is_none_or(|b| v != b) && passes(v)
                    } else {
                        false
                    }
                })
                .collect())
        };
        // A pixel mask has no boundary mesh, so every cell below MaxOrder is
        // tested at nine points.
        self.fill_cells(
            &maps, maxorder, minorder, oversample, iproj_min, b, &test, false, cmode, &method, None,
        )
    }

    /// The cells over the bounding box `b` at `minorder` that `test` finds
    /// in the region of interest, put into a CellList by [`put_box`] and
    /// incorporated into the Moc by `IncorporateCells`. `boundary` is a mesh
    /// along the boundary of a Region in grid coordinates at `maxorder`, with
    /// its spacing, from which the cells the boundary passes through are
    /// recorded before the search. With `complement`, the cells collected are
    /// those whose test points `test` finds outside the region of interest,
    /// and they are negated when incorporated, as the cells of a Region that
    /// covers most of the sky are found.
    #[allow(clippy::too_many_arguments)]
    fn fill_cells(
        &mut self,
        maps: &[Option<DynMapping>],
        maxorder: i32,
        minorder: i32,
        oversample: i32,
        iproj: usize,
        b: [i64; 4],
        test: &InsideTest,
        complement: bool,
        cmode: CmpOperator,
        method: &str,
        boundary: Option<&(PointSet, f64)>,
    ) -> AstResult<()> {
        let mut clist = CellList {
            maxorder,
            maps: (0..=maxorder)
                .map(|i| {
                    (i >= minorder).then(|| {
                        Box::new(XphMap::new(i as u32, XPH_PROJECTIONS[iproj])) as DynMapping
                    })
                })
                .collect(),
            ix: vec![Vec::new(); (maxorder + 1) as usize],
            iy: vec![Vec::new(); (maxorder + 1) as usize],
            bkey: vec![Vec::new(); (maxorder + 1) as usize],
            brad: vec![0; (maxorder + 1) as usize],
            boundary: false,
            outside: complement,
        };
        if let Some((mesh, spacing)) = boundary {
            boundary_keys(&mut clist, mesh, minorder, *spacing);
        }
        put_box(
            maps,
            [b[0], b[1]],
            [b[2], b[3]],
            minorder,
            &mut clist,
            test,
            method,
        )?;
        self.incorporate_cells(&clist, oversample, complement, cmode, method)
    }

    /// moc.c `IncorporateCells`: the cells in `clist`, at each order taken to
    /// HPX12 nested indices, sorted, gathered into ranges and taken to
    /// MaxOrder, combined with the Moc.
    fn incorporate_cells(
        &mut self,
        clist: &CellList,
        oversample: i32,
        negate: bool,
        cmode: CmpOperator,
        method: &str,
    ) -> AstResult<()> {
        let nold = self.nrange();
        for order in 0..=clist.maxorder {
            let o = order as usize;
            let len = clist.ix[o].len();
            if len == 0 {
                continue;
            }
            let mut pts = PointSet::zeros(len, 2);
            for (i, (&x, &y)) in clist.ix[o].iter().zip(&clist.iy[o]).enumerate() {
                pts.point_mut(i).copy_from_slice(&[x as f64, y as f64]);
            }
            let map = clist.maps[o].as_ref().expect("map at each order in use");
            let hpx = map.transform(&pts, true)?;
            let mut nested = Vec::with_capacity(len);
            for i in 0..len {
                let p = hpx.point(i);
                if is_bad(p[0]) || is_bad(p[1]) {
                    return Err(AstError::new(
                        ErrorCode::Inter,
                        format!(
                            "{method}(Moc): Bad HPX12 grid coord element {i} order {order} \
                             (internal programming error)."
                        ),
                    ));
                }
                nested.push(xy_to_nested(
                    order,
                    p[0].round() as i32,
                    p[1].round() as i32,
                ));
            }
            nested.sort_unstable();
            let shift = 2 * (clist.maxorder - order - oversample);
            let mut k = 0;
            while k < nested.len() {
                let ilow = nested[k];
                let mut ihigh = ilow;
                k += 1;
                while k < nested.len() && nested[k] == ihigh + 1 {
                    ihigh += 1;
                    k += 1;
                }
                if shift > 0 {
                    self.range
                        .extend([ilow << shift, ((ihigh + 1) << shift) - 1]);
                } else {
                    self.range.extend([ilow >> -shift, ihigh >> -shift]);
                }
            }
        }
        // The ranges are at the Moc's own MaxOrder, below the order of the
        // finest cells by `oversample` (moc.c fixed upstream in 28473801).
        self.moc_norm(negate, cmode, nold, clist.maxorder - oversample, method)
    }
}

/// The four HPX-like projections, in the order of their C codes 0 to 3.
const XPH_PROJECTIONS: [XphProjection; 4] = [
    XphProjection::Hpx0,
    XphProjection::Hpx12,
    XphProjection::Xphn,
    XphProjection::Xphs,
];

/// Whether `v` passes the test `oper` against `value`.
fn pixel_passes<T: PixelValue>(v: T, value: T, oper: PixelOper) -> bool {
    match oper {
        PixelOper::Lt => v < value,
        PixelOper::Le => v <= value,
        PixelOper::Eq => v == value,
        PixelOper::Ne => v != value,
        PixelOper::Ge => v >= value,
        PixelOper::Gt => v > value,
    }
}

/// moc.c `GetHPX12FrameSet`: a FrameSet whose base Frame is HPX12 grid
/// coordinates at `order` and whose current Frame is ICRS.
fn hpx12_frameset(order: i32) -> AstResult<FrameSet> {
    let mut grid = crate::frames::BasicFrameBuilder::new(2).build()?;
    Frame::set_domain(&mut grid, "GRID")?;
    let mut fs = FrameSet::new(Box::new(grid));
    fs.add_frame(
        FrameRef::Base,
        Box::new(hpx12_grid_to_icrs(order)?),
        Box::new(SkyFrame::new(SkySystem::Icrs)),
    )?;
    Ok(fs)
}

/// Pass every cell of the box of cells at `order` from `lbnd` to `ubnd`
/// (1-based grid indices, inclusive) to [`put_cell`], in raster order with X
/// fastest, at most [`BOXCHUNK`] cells at a time, so that the memory used for
/// their test points is bounded however many cells the box holds.
// C: moc.c PutBox
fn put_box(
    maps: &[Option<DynMapping>],
    lbnd: [i64; 2],
    ubnd: [i64; 2],
    order: i32,
    clist: &mut CellList,
    test: &InsideTest,
    method: &str,
) -> AstResult<()> {
    let nx = ubnd[0] - lbnd[0] + 1;
    let ncell = nx * (ubnd[1] - lbnd[1] + 1);
    let mut nchunk = ncell.min(BOXCHUNK);
    if nchunk <= 0 {
        return Ok(());
    }
    let mut ix = vec![0_i64; nchunk as usize];
    let mut iy = vec![0_i64; nchunk as usize];
    let mut icell = 0;
    while icell < ncell {
        if nchunk > ncell - icell {
            nchunk = ncell - icell;
        }
        for k in 0..nchunk {
            ix[k as usize] = lbnd[0] + (icell + k) % nx;
            iy[k as usize] = lbnd[1] + (icell + k) / nx;
        }
        let n = nchunk as usize;
        put_cell(maps, &ix[..n], &iy[..n], order, clist, test, None, method)?;
        icell += nchunk;
    }
    Ok(())
}

/// How [`put_cell`] treats a cell on the boundary path.
// C: moc.c BSTATE_CENTRE, BSTATE_SPLIT and BSTATE_OUT.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BState {
    /// Decide the cell from its center.
    Centre,
    /// Subdivide the cell without testing it.
    Split,
    /// Drop the cell without testing it.
    Out,
}

/// The number of used children (zero to four) of each cell `(ix, iy)` at
/// `order` in the HPX-like projection whose Mappings `clist` holds.
///
/// Not every cell of such a projection is used: in an HPX projection the
/// cells of two facets appear twice and only one copy of each is used, and
/// in an XPH projection the boundaries between the gores cut cells in half,
/// each half used in one gore. A cell with four used children lies wholly
/// within one gore, a cell with none shows no sky that used cells elsewhere
/// do not, and a cell with some is cut by a boundary of the projection.
/// A child is used if its center comes back unchanged from a transformation
/// to HPX12 and back at the child's order.
// C: moc.c UsedChildren.
fn used_children(clist: &CellList, order: i32, ix: &[i64], iy: &[i64]) -> AstResult<Vec<u8>> {
    let ncell = ix.len();
    let mut ps1 = PointSet::zeros(4 * ncell, 2);
    let mut k = 0;
    for icell in 0..ncell {
        for j in 0..2 {
            for i in 0..2 {
                ps1.point_mut(k).copy_from_slice(&[
                    (2 * ix[icell] - 1 + i) as f64,
                    (2 * iy[icell] - 1 + j) as f64,
                ]);
                k += 1;
            }
        }
    }
    let map = clist.maps[(order + 1) as usize]
        .as_ref()
        .expect("map at each order in use");
    let ps2 = map.transform(&ps1, true)?;
    let ps3 = map.transform(&ps2, false)?;
    let (px, py) = (ps1.axis(0), ps1.axis(1));
    let (qx, qy) = (ps3.axis(0), ps3.axis(1));
    // An unused child moves by at least a cell or becomes bad.
    Ok((0..ncell)
        .map(|icell| {
            (4 * icell..4 * icell + 4)
                .filter(|&p| {
                    !is_bad(qx[p])
                        && !is_bad(qy[p])
                        && (qx[p] - px[p]).abs() < HALF
                        && (qy[p] - py[p]).abs() < HALF
                })
                .count() as u8
        })
        .collect())
}

/// Put into `clist` the cells at order `order` that are wholly inside the
/// region of interest, and below MaxOrder divide each cell on its edge into
/// its four children and put those in turn.
///
/// At MaxOrder each cell is tested at its center alone.
/// Below it, if `clist` records the cells the boundary of a Region passes
/// through, a cell the boundary may pass through, or one cut by a boundary
/// between the gores of the projection, is subdivided without being tested,
/// a cell with no used children is dropped, and every other cell is decided
/// from its center.
/// Otherwise each cell is tested at nine points over it, unless `inorout`
/// says it is wholly in (negative) or out (positive); a cell partly in is
/// subdivided, each child marked in or out where its four corners agree.
/// With `clist.outside`, a test point is in the region of interest when it
/// is on the sky and `test` finds it outside.
// C: moc.c `PutCell`.
#[allow(clippy::too_many_arguments)]
fn put_cell(
    maps: &[Option<DynMapping>],
    ix: &[i64],
    iy: &[i64],
    order: i32,
    clist: &mut CellList,
    test: &InsideTest,
    inorout: Option<&[i32]>,
    method: &str,
) -> AstResult<()> {
    let ncell = ix.len();
    // C also requires the region of interest to be a Region; only
    // `add_region` passes a boundary mesh, so only it sets `clist.boundary`.
    let bpath = clist.boundary && order < clist.maxorder;
    let npoint = if order == clist.maxorder || bpath {
        1
    } else {
        9
    };
    let bstate = if bpath {
        let nused = used_children(clist, order, ix, iy)?;
        Some(
            (0..ncell)
                .map(|icell| {
                    if nused[icell] == 0 {
                        BState::Out
                    } else if nused[icell] < 4 || in_boundary(clist, order, ix[icell], iy[icell]) {
                        BState::Split
                    } else {
                        BState::Centre
                    }
                })
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let unknown = |icell: usize| inorout.is_none_or(|io| io[icell] == 0);
    let tested = |icell: usize| {
        unknown(icell) && bstate.as_ref().is_none_or(|bs| bs[icell] == BState::Centre)
    };
    let psize = (0..ncell).filter(|&icell| tested(icell)).count();
    let inside = if psize == 0 {
        Vec::new()
    } else {
        let mut ps1 = PointSet::zeros(psize * npoint, 2);
        let mut ip = 0;
        for icell in 0..ncell {
            if !tested(icell) {
                continue;
            }
            let (x, y) = (ix[icell] as f64, iy[icell] as f64);
            if npoint == 1 {
                ps1.point_mut(ip).copy_from_slice(&[x, y]);
                ip += 1;
            } else {
                for j in -1..=1 {
                    for i in -1..=1 {
                        ps1.point_mut(ip)
                            .copy_from_slice(&[x + HALF * f64::from(i), y + HALF * f64::from(j)]);
                        ip += 1;
                    }
                }
            }
        }
        let map = maps[order as usize]
            .as_ref()
            .expect("map at each order in use");
        let mut inside = test(&map.transform(&ps1, true)?)?;
        // If the cells to collect are those outside the Region, the region
        // of interest is the set of points on the sky that the Region does
        // not contain. The Region gives bad values both for a point outside
        // it and for a point that is not on the sky, so the test points are
        // transformed into HPX12 to tell the two apart: a point that is not
        // on the sky, in a gore of the projection or in the unused half of a
        // cell cut by a gore boundary of an XPH projection, has bad HPX12
        // coordinates (see `used_children`). A point in an unused copy of a
        // cell of an HPX projection is on the sky and is moved to the used
        // copy, so it is tested like any other point.
        if clist.outside {
            let hpx12 = clist.maps[order as usize]
                .as_ref()
                .expect("map at each order in use")
                .transform(&ps1, true)?;
            for (ipoint, flag) in inside.iter_mut().enumerate() {
                let p = hpx12.point(ipoint);
                *flag = !*flag && !is_bad(p[0]) && !is_bad(p[1]);
            }
        }
        inside
    };

    let o = order as usize;
    let mut sub_ix = Vec::new();
    let mut sub_iy = Vec::new();
    let mut sub_io = Vec::new();
    let mut pin = 0;
    for icell in 0..ncell {
        let state = bstate.as_ref().map(|bs| bs[icell]);
        let (allin, allout, flags) = if state == Some(BState::Split) {
            (false, false, None)
        } else if state == Some(BState::Out) {
            (false, true, None)
        } else if unknown(icell) {
            let flags = &inside[pin..pin + npoint];
            pin += npoint;
            (
                flags.iter().all(|&f| f),
                !flags.iter().any(|&f| f),
                Some(flags),
            )
        } else if inorout.expect("known in or out")[icell] > 0 {
            (false, true, None)
        } else {
            (true, false, None)
        };
        if allin {
            if clist.ix[o].len() >= (i32::MAX - 2) as usize {
                return Err(AstError::new(
                    ErrorCode::Bgmoc,
                    format!("{method}(Moc): The normalised MOC has too many elements."),
                ));
            }
            clist.ix[o].push(ix[icell]);
            clist.iy[o].push(iy[icell]);
        } else if !allout && order < clist.maxorder {
            for (j, k0) in [(0, 0), (1, 3)] {
                for (i, dk) in [(0, 0), (1, 1)] {
                    sub_ix.push(2 * ix[icell] - 1 + i);
                    sub_iy.push(2 * iy[icell] - 1 + j);
                    // On the nine-point path the corners of each child say
                    // whether it is wholly in or out; on the boundary path
                    // nothing is known about it.
                    if npoint == 9 {
                        let flags = flags.expect("a partly inside cell was tested");
                        let k = k0 + dk;
                        let corners = [flags[k], flags[k + 1], flags[k + 3], flags[k + 4]];
                        let sin = corners.iter().all(|&f| f);
                        let sout = !corners.iter().any(|&f| f);
                        sub_io.push(i32::from(sout) - i32::from(sin));
                    }
                }
            }
        }
    }
    if !sub_ix.is_empty() {
        put_cell(
            maps,
            &sub_ix,
            &sub_iy,
            order + 1,
            clist,
            test,
            (npoint == 9).then_some(sub_io.as_slice()),
            method,
        )?;
    }
    Ok(())
}

// ============================================================================
// RegionGeometry
// ============================================================================

impl RegionGeometry for Moc {
    fn region_data(&self) -> &RegionData {
        &self.data
    }

    fn region_data_mut(&mut self) -> &mut RegionData {
        &mut self.data
    }

    /// moc.c `Transform` in ICRS: the HPX12 grid cell holding each point at
    /// MaxOrder, as a nested index, searched for among the ranges.
    fn reg_base_inside(&self, pts: &PointSet) -> AstResult<Vec<bool>> {
        // An empty Moc, which may have no MaxOrder, contains no position and
        // needs no Mapping.
        if self.range.is_empty() {
            return Ok(vec![false; pts.npoint()]);
        }
        let order = self.max_order();
        let map = self.cached_mapping(order)?;
        let grid = map.transform(pts, true)?;
        Ok((0..grid.npoint())
            .map(|i| {
                let p = grid.point(i);
                let inest = pos_to_nested(order, p[0], p[1]);
                self.range
                    .chunks(2)
                    .find(|r| r[1] >= inest)
                    .is_some_and(|r| r[0] <= inest)
            })
            .collect())
    }

    /// moc.c `RegBaseBox`: the box round the boundary mesh, its RA range
    /// whichever of the two taken about RA 0 and about RA 12h is narrower.
    /// An empty Moc gets the box of an empty Region (upper bounds below
    /// lower), and a Moc of the whole sky the whole sky.
    fn reg_base_box(&self) -> AstResult<(Vec<f64>, Vec<f64>)> {
        if let Some((lb, ub)) = self.cache.borrow().bounds {
            return Ok((lb.to_vec(), ub.to_vec()));
        }
        if self.nrange() == 0 {
            let bounds = ([1.0, 1.0], [-1.0, -1.0]);
            self.cache.borrow_mut().bounds = Some(bounds);
            return Ok((bounds.0.to_vec(), bounds.1.to_vec()));
        }
        if self.nrange() == 1
            && self.range[0] == 0
            && self.range[1] == 12 * (1_i64 << (2 * self.max_order())) - 1
        {
            let bounds = ([0.0, -DPIBY2], [2.0 * DPI, DPIBY2]);
            self.cache.borrow_mut().bounds = Some(bounds);
            return Ok((bounds.0.to_vec(), bounds.1.to_vec()));
        }
        let mesh = self.base_mesh_rows()?;
        let (mut mindec, mut maxdec) = (f64::MAX, -f64::MAX);
        let (mut minra0, mut maxra0) = (f64::MAX, -f64::MAX);
        let (mut minra12, mut maxra12) = (f64::MAX, -f64::MAX);
        for p in &mesh {
            let (ra, dec) = (p[0], p[1]);
            if dec < mindec {
                mindec = dec;
            }
            if dec > maxdec {
                maxdec = dec;
            }
            let mut ra12 = reduce_turns(ra);
            while ra12 < 0.0 {
                ra12 += 2.0 * DPI;
            }
            while ra12 > 2.0 * DPI {
                ra12 -= 2.0 * DPI;
            }
            if ra12 < minra12 {
                minra12 = ra12;
            }
            if ra12 > maxra12 {
                maxra12 = ra12;
            }
            let mut ra0 = reduce_turns(ra);
            while ra0 < -DPI {
                ra0 += 2.0 * DPI;
            }
            while ra0 > DPI {
                ra0 -= 2.0 * DPI;
            }
            if ra0 < minra0 {
                minra0 = ra0;
            }
            if ra0 > maxra0 {
                maxra0 = ra0;
            }
        }
        let (lra, ura) = if maxra0 - minra0 < maxra12 - minra12 {
            (minra0, maxra0)
        } else {
            (minra12, maxra12)
        };
        let bounds = ([lra, mindec], [ura, maxdec]);
        self.cache.borrow_mut().bounds = Some(bounds);
        Ok((bounds.0.to_vec(), bounds.1.to_vec()))
    }

    fn reg_base_mesh(&self) -> AstResult<Vec<Vec<f64>>> {
        self.base_mesh_rows()
    }

    /// region.c `GetBounded`: a Region on the sky is bounded.
    fn is_bounded_inner(&self) -> AstResult<bool> {
        Ok(self.data.closed_curve_bounded())
    }

    fn remap_defining_points(&mut self, _mapping: &dyn Mapping, _forward: bool) -> AstResult<()> {
        // A Moc's cells stay in ICRS, its base Frame.
        self.data.invalidate_cache();
        Ok(())
    }
}

// ============================================================================
// Region
// ============================================================================

impl Region for Moc {
    fn def_unc_cache(&self) -> Option<&std::cell::RefCell<Option<DynRegion>>> {
        Some(&self.data.def_unc)
    }

    /// moc.c `RegTrace`: interpolated linearly between the boundary mesh
    /// points in order round each perimeter, the whole distance covering
    /// every perimeter in turn. A distance between the end of one perimeter
    /// and the start of the next is bad, so that a curve drawn through the
    /// positions breaks there.
    fn reg_trace(&self, dist: &[f64]) -> AstResult<Option<PointSet>> {
        super::traced_positions(&self.data.frameset, dist, || {
            self.with_base_mesh(|mesh, meshdist| {
                let len = meshdist.len();
                // C indexes the mesh with `meshdist[0]` for a distance below 0,
                // reading before the start of the mesh when that is negative;
                // that position is bad here.
                let at = |imesh: i32| -> [f64; 2] {
                    match usize::try_from(imesh) {
                        Ok(i) => [mesh[i][0], mesh[i][1]],
                        Err(_) => [BAD_VALUE, BAD_VALUE],
                    }
                };
                let mut x = Vec::with_capacity(dist.len());
                let mut y = Vec::with_capacity(dist.len());
                for &di in dist {
                    let xd = di * (len as f64 - 1.0);
                    // C's (int) cast, which truncates. A distance far outside 0
                    // to 1, which the cast cannot hold, is undefined in C; here
                    // the index saturates and takes an end of the trace.
                    let jlo = xd as i32;
                    let jhi = jlo.saturating_add(1);
                    let whi = xd - f64::from(jlo);
                    let wlo = 1.0 - whi;
                    let p = if jlo < 0 {
                        at(meshdist[0])
                    } else if jhi as usize >= len {
                        at(meshdist[len - 1])
                    } else {
                        let imesh_hi = meshdist[jhi as usize];
                        if imesh_hi < 0 {
                            [BAD_VALUE, BAD_VALUE]
                        } else {
                            let lo = &mesh[meshdist[jlo as usize].unsigned_abs() as usize];
                            let hi = &mesh[imesh_hi as usize];
                            [wlo * lo[0] + whi * hi[0], wlo * lo[1] + whi * hi[1]]
                        }
                    };
                    x.push(p[0]);
                    y.push(p[1]);
                }
                [x, y]
            })
        })
    }

    fn explicit_unc(&self) -> Option<&DynRegion> {
        self.data.uncertainty.as_ref()
    }

    fn point_in_region(&self, point: &[f64]) -> AstResult<bool> {
        let pts = PointSet::from_rows(std::iter::once(point));
        let out = Mapping::transform(self, &pts, true)?;
        Ok(out.point(0).iter().any(|&v| !is_bad(v)))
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

    /// The Closed attribute, which a Moc stores but does not use.
    ///
    /// Whether a position on the boundary of a Moc is inside it is
    /// undefined: it may be inside or outside, depending on the position
    /// and the Moc.
    /// [`Region::is_closed`] describes the attribute for other Regions.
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

    /// The MeshSize attribute, which a Moc uses only for meshes covering its
    /// interior.
    ///
    /// A mesh covering the boundary of a Moc, such as
    /// [`region_mesh`](Region::region_mesh) gives, has a point at the
    /// outer corners of every HEALPix cell, at
    /// [MaxOrder](Moc::max_order), that touches the boundary, whatever the
    /// MeshSize.
    /// A Moc that is empty or covers the whole sky has no boundary, and its
    /// boundary mesh is a single point with [`BAD_VALUE`] on both axes.
    /// A mesh covering the interior, such as
    /// [`region_grid`](Region::region_grid) gives, uses MeshSize as for any
    /// Region; [`Region::mesh_size`] describes the attribute.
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
        let mesh = self.base_mesh_rows()?;
        Ok(PointSet::from_rows(mesh.iter().map(|p| p.as_slice())))
    }

    fn base_grid(&self) -> AstResult<PointSet> {
        super::data::region_base_grid(self)
    }

    fn base_points(&self) -> AstResult<PointSet> {
        Ok(PointSet::zeros(0, 2))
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

    fn reg_frame_attrib<'a>(
        &mut self,
        setting: &super::FrameSetting<'a>,
    ) -> AstResult<super::FrameSetting<'a>> {
        super::data::region_frame_attrib(self, setting)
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

    // moc.c `GetDefUnc`: a Circle at the ICRS origin whose radius is the
    // resolution at MaxOrder.
    fn get_def_unc(&self) -> AstResult<DynRegion> {
        if let Some(unc) = &self.cache.borrow().unc {
            return Ok(unc.clone_region());
        }
        let res = DD2R * order_to_res(self.max_order()) / 3600.0;
        let bfrm = self.data.frameset.base().snapshot();
        let unc: DynRegion = Box::new(
            CircleBuilder::from_dyn(bfrm, vec![0.0, 0.0])?
                .radius(res)
                .build()?,
        );
        self.cache.borrow_mut().unc = Some(unc.clone_region());
        Ok(unc)
    }

    fn reg_perm_axes(&mut self, perm: &[usize]) -> AstResult<()> {
        self.data.perm_axes(perm)
    }

    // moc.c `RegPins`: each point is on the boundary if a mesh point lies
    // within the resolution at MaxOrder plus the diagonal of the
    // uncertainty's bounding box of it, in Dec and in RA scaled by
    // cos(Dec). The points are taken in order of Dec, then RA.
    fn reg_pins_mask(
        &self,
        pts: &PointSet,
        unc: Option<&dyn Region>,
    ) -> AstResult<(bool, Vec<bool>)> {
        if pts.ncoord() != 2 {
            return Err(AstError::new(
                ErrorCode::Inter,
                format!(
                    "astRegPins(Moc): Illegal number of axis values per point ({}) in the \
                     supplied PointSet - should be 2 (internal AST programming error).",
                    pts.ncoord()
                ),
            ));
        }
        if let Some(u) = unc
            && u.naxes() != 2
        {
            return Err(AstError::new(
                ErrorCode::Inter,
                format!(
                    "astRegPins(Moc): Illegal number of axes ({}) in the supplied uncertainty \
                     Region - should be 2 (internal AST programming error).",
                    u.naxes()
                ),
            ));
        }
        let l1 = DD2R * order_to_res(self.max_order()) / 3600.0;
        let l2 = match unc {
            Some(u) => {
                let (lbnd, ubnd) = u.get_region_bounds()?;
                u.distance(&lbnd, &ubnd)?
            }
            None => 0.0,
        };
        let drad = l1 + l2;
        let mesh = self.base_mesh_rows()?;
        let len_mesh = mesh.len();
        let len_pins = pts.npoint();

        let mut index: Vec<usize> = (0..len_pins).collect();
        let decra = |i: usize| (pts.point(i)[1], pts.point(i)[0]);
        index.sort_by(|&a, &b| {
            let (da, ra) = decra(a);
            let (db, rb) = decra(b);
            da.partial_cmp(&db)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal))
        });

        let mut mask = vec![false; len_pins];
        let mut result = true;
        let mut imesh = 0;
        for &ipin in &index {
            let (dec_pin, ra_pin) = decra(ipin);
            let cosdec = crate::math::cos(dec_pin);
            let (ra_low, ra_high) = if cosdec > 0.0 {
                let dra = drad / crate::math::cos(dec_pin);
                (ra_pin - dra, ra_pin + dra)
            } else {
                (-f64::MAX, f64::MAX)
            };
            let dec_low = dec_pin - drad;
            let dec_high = dec_pin + drad;
            while imesh < len_mesh && mesh[imesh][1] < dec_low {
                imesh += 1;
            }
            if imesh == len_mesh {
                result = false;
                break;
            }
            let mut on = false;
            for p in &mesh[imesh..] {
                if p[1] > dec_high {
                    break;
                }
                let mut dra = reduce_turns(p[0] - ra_pin);
                while dra >= DPI {
                    dra -= 2.0 * DPI;
                }
                while dra < -DPI {
                    dra += 2.0 * DPI;
                }
                dra += ra_pin;
                if dra >= ra_low && dra <= ra_high {
                    on = true;
                    break;
                }
            }
            if on {
                mask[ipin] = true;
            } else {
                result = false;
            }
        }
        Ok((result, mask))
    }

    fn clone_region(&self) -> DynRegion {
        Box::new(self.clone())
    }
}

// ============================================================================
// Frame
// ============================================================================

impl Frame for Moc {
    region_frame_attrs!();

    fn naxes(&self) -> usize {
        self.data.frameset.current().naxes()
    }

    fn match_axes_x(&self, frm1: &dyn Frame) -> AstResult<Vec<i32>> {
        self.data.frameset.current().match_axes_x(frm1)
    }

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

    fn get_axis(&self, axis: usize) -> AxisKind {
        self.data.frameset.current().get_axis(axis)
    }

    // region.c `RemoveRegions`: a Region becomes its Frame.
    fn frame_without_regions(&self) -> Option<DynFrame> {
        Some(self.get_region_frame())
    }

    fn snapshot(&self) -> DynFrame {
        Box::new(self.clone())
    }

    fn simplify_frame(&self) -> AstResult<Option<DynFrame>> {
        simplify_frame_via_mapping(self)
    }

    fn map_from(&self, previous: &dyn Frame) -> AstResult<DynMapping> {
        self.data.frameset.current().map_from(previous)
    }
}

// ============================================================================
// Mapping
// ============================================================================

impl Mapping for Moc {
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

    // region.c `RemoveRegions`: a Region becomes its Frame, which as a
    // Mapping is a UnitMap with its number of axes.
    fn mapping_without_regions(&self) -> Option<DynMapping> {
        Some(Box::new(UnitMap::within_limit(self.nin())))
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

    // C's `Frame` overrides `astDoNotSimplify` to zero (frame.c:3511-3554).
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
        // A Region's forward and inverse transforms are identical.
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

    // A Moc inherits region.c `Simplify`, which simplifies the FrameSet and
    // the uncertainty.
    fn simplified(&self, _gate: ViaSimplify) -> AstResult<(DynMapping, bool)> {
        match self.parent_region_simplify()? {
            Some(new) => Ok((new.clone_box(), true)),
            None => Ok((self.clone_box(), false)),
        }
    }

    fn rate(&self, at: &[f64], ax1: usize, ax2: usize) -> AstResult<f64> {
        crate::mappings::validate_rate(self, at, ax1, ax2)?;
        crate::mappings::rate::numeric_rate(self, at, ax1, ax2)
    }

    // moc.c `Equal`: region.c `Equal`, then the same MaxOrder and ranges.
    fn equal(&self, other: &dyn Mapping) -> bool {
        super::data::region_equal(self, other)
            .is_some_and(|other| self.max_order() == other.max_order() && self.range == other.range)
    }

    fn clone_box(&self) -> DynMapping {
        Box::new(self.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::BasicFrameBuilder;
    use crate::regions::{Circle, CmpRegionBuilder, NullRegionBuilder};

    fn empty_cell_list(maxorder: i32) -> CellList {
        let n = maxorder as usize + 1;
        CellList {
            outside: false,
            maxorder,
            maps: Vec::new(),
            ix: Vec::new(),
            iy: Vec::new(),
            bkey: vec![Vec::new(); n],
            brad: vec![0; n],
            boundary: false,
        }
    }

    #[test]
    fn parent_index_inverts_the_child_rule() {
        // A cell (ix, iy) at one order has children 2*ix - 1 + a, a in {0, 1}, at the next.
        for ix in -4..=4_i64 {
            for a in 0..2_i64 {
                assert_eq!(parent_index(2 * ix - 1 + a), ix, "child of {ix}");
            }
        }
    }

    #[test]
    fn cell_key_packs_both_indices_without_collision() {
        assert_ne!(cell_key(1, 2), cell_key(2, 1));
        assert_eq!(cell_key(3, -5), ((-5 + KEYBIAS) << 32) | (3 + KEYBIAS));
        assert_eq!((cell_key(3, -5) & 0xFFFF_FFFF) - KEYBIAS, 3);
        assert_eq!((cell_key(3, -5) >> 32) - KEYBIAS, -5);
    }

    #[test]
    fn boundary_keys_records_the_ancestors_of_each_mesh_point() {
        let mut clist = empty_cell_list(3);
        // Both points lie in cell (4, 4) at order 3.
        let mesh = PointSet::from_rows([[4.2, 4.4], [4.4, 4.3]]);
        boundary_keys(&mut clist, &mesh, 0, 0.7);
        assert!(clist.boundary);
        assert!(clist.bkey[3].is_empty());
        assert_eq!(clist.bkey[2], vec![cell_key(2, 2)]);
        assert_eq!(clist.bkey[1], vec![cell_key(1, 1)]);
        assert_eq!(clist.bkey[0], vec![cell_key(1, 1)]);
        assert_eq!(&clist.brad[0..3], &[1, 1, 1]);
    }

    #[test]
    fn boundary_keys_widens_the_radius_for_a_coarse_mesh() {
        let mut clist = empty_cell_list(3);
        let mesh = PointSet::from_rows([[4.2, 4.4]]);
        boundary_keys(&mut clist, &mesh, 0, 3.0);
        // A spacing of 3 maxorder cells is 1.5 cells at order 2, 0.75 at order 1, 0.375 at order 0.
        assert_eq!(&clist.brad[0..3], &[1, 1, 2]);
    }

    #[test]
    fn in_boundary_tests_the_dilated_neighborhood() {
        let mut clist = empty_cell_list(3);
        let mesh = PointSet::from_rows([[4.2, 4.4]]);
        boundary_keys(&mut clist, &mesh, 0, 0.7);
        assert!(in_boundary(&clist, 2, 2, 2));
        assert!(in_boundary(&clist, 2, 3, 3));
        assert!(in_boundary(&clist, 2, 1, 1));
        assert!(!in_boundary(&clist, 2, 4, 4));
        assert!(!in_boundary(&clist, 3, 4, 4));
    }

    fn plane() -> crate::frames::BasicFrame {
        BasicFrameBuilder::new(2).build().unwrap()
    }

    fn plane_circle(x: f64, y: f64, r: f64) -> Circle {
        CircleBuilder::new(plane(), vec![x, y])
            .unwrap()
            .radius(r)
            .build()
            .unwrap()
    }

    #[test]
    fn mesh_length_sums_the_closed_loop() {
        let square = PointSet::from_rows([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        assert_eq!(mesh_length(&square), Some(4.0));
        let holed = PointSet::from_rows([[0.0, 0.0], [1.0, 0.0], [BAD_VALUE, 1.0]]);
        assert_eq!(mesh_length(&holed), None);
        assert_eq!(mesh_length(&PointSet::zeros(0, 2)), None);
    }

    #[test]
    fn mesh_scale_measures_the_longest_leaf() {
        // Two circles in a plain 2-D Frame stand in for grid coordinates.
        let both = CmpRegionBuilder::new(
            plane_circle(0.0, 0.0, 10.0),
            plane_circle(100.0, 0.0, 30.0),
            CmpOperator::Or,
        )
        .unwrap()
        .build()
        .unwrap();
        let (mut length, mut spacing) = (0.0, 0.0);
        assert!(mesh_scale(&both, None, 8, &mut length, &mut spacing).unwrap());
        let circumference = 2.0 * std::f64::consts::PI * 30.0;
        assert!(
            (length - circumference).abs() < 0.01 * circumference,
            "{length}"
        );
        assert_eq!(spacing, 0.0);
    }

    #[test]
    fn mesh_scale_takes_the_cell_size_of_a_moc_leaf() {
        let mut moc = Moc::new();
        moc.set_max_order(5).unwrap();
        moc.add_cell(CmpOperator::Or, 5, 100).unwrap();
        let (mut length, mut spacing) = (0.0, 0.0);
        assert!(mesh_scale(&moc, None, 8, &mut length, &mut spacing).unwrap());
        assert_eq!(spacing, 8.0);
        assert_eq!(length, 0.0);
    }

    #[test]
    fn mesh_scale_rejects_a_region_without_a_measurable_mesh() {
        let null = NullRegionBuilder::new(plane()).build().unwrap();
        let (mut length, mut spacing) = (0.0, 0.0);
        // Either an Ok(false) or the error the mesh call raised is a rejection.
        assert!(!matches!(
            mesh_scale(&null, None, 8, &mut length, &mut spacing),
            Ok(true)
        ));
    }

    #[test]
    fn boundary_mesh_chooses_the_mesh_size_from_the_length() {
        let mut circle = plane_circle(0.0, 0.0, 1000.0);
        let (mesh, spacing) = boundary_mesh(&mut circle, 8).unwrap();
        // 6284, within the chord sum's rounding.
        let n = (2.0 * std::f64::consts::PI * 1000.0_f64).ceil() as usize;
        assert!(mesh.npoint().abs_diff(n) <= 1, "{}", mesh.npoint());
        assert_eq!(circle.mesh_size(), mesh.npoint());
        assert!((spacing - 1.0).abs() < 1e-3, "{spacing}");

        let mut small = plane_circle(0.0, 0.0, 10.0);
        let (mesh, _) = boundary_mesh(&mut small, 8).unwrap();
        assert_eq!(mesh.npoint(), 200);
    }

    #[test]
    fn boundary_mesh_clamps_the_mesh_size() {
        let mut huge = plane_circle(0.0, 0.0, 400_000.0);
        let (mesh, spacing) = boundary_mesh(&mut huge, 8).unwrap();
        assert_eq!(mesh.npoint(), MESHMAX);
        assert!(spacing > 1.0, "{spacing}");
        let mut null = NullRegionBuilder::new(plane()).build().unwrap();
        assert!(boundary_mesh(&mut null, 8).is_none());
    }

    #[test]
    fn bounds_beyond_any_grid_index_are_an_error() {
        // The map from the order-2 grid to the order-1 grid scales by 1e300
        // (either sign), so the corners land beyond any 64-bit index.
        for scale in [1e-300, -1e-300] {
            let shrink = crate::mappings::WinMap::from_corners(
                &[0.0, 0.0],
                &[1.0, 1.0],
                &[0.0, 0.0],
                &[scale, scale],
            )
            .unwrap();
            let maps: Vec<Option<DynMapping>> = vec![
                None,
                Some(Box::new(shrink)),
                Some(Box::new(UnitMap::within_limit(2))),
            ];
            let err = bounds_at_minorder(&maps, 2, 1, [-5, -5, 5, 5], "astAddRegion").unwrap_err();
            assert_eq!(err.code(), ErrorCode::Nodef, "scale {scale}");
        }
    }

    #[test]
    fn a_margin_beyond_any_grid_index_is_an_error() {
        assert_eq!(
            widen_by_one_cell([1, 2, 3, 4], "astAddRegion").unwrap(),
            [0, 1, 4, 5]
        );
        for b in [[i64::MIN, 0, 0, 0], [0, 0, 0, i64::MAX]] {
            let err = widen_by_one_cell(b, "astAddRegion").unwrap_err();
            assert_eq!(err.code(), ErrorCode::Nodef, "{b:?}");
        }
    }
}
