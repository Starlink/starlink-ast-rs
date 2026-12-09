// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Masking data grids with Regions: see [`mask`].

// C: `astMask<X>`. A Region class masks a grid through
// `Region::mask_data`: region.c `Mask<X>` for most classes, which
// classifies the pixels of the Region's bounding box by resampling an array
// of flags through the Region, and its own method for PointList
// (pointlist.c `Mask<X>`), which sets the pixels its points fall in. C has
// one `Mask<X>` per element type; the trait method takes the data as a
// `MaskData`, one variant per type, so that it can be called on a
// `dyn Region`, and `mask` wraps a typed array in it.

use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::BasicFrameBuilder;
use crate::mappings::helpers::is_bad;
use crate::mappings::{
    Interp, Mapping, ResampleFlags, ResampleInput, ResampleOptions, ResampleOutput, resample,
};
use crate::pixel::PixelValue;
use crate::regions::{DynRegion, Region};

/// A data array to mask and the value to set, one variant per element type
/// C's `astMask<X>` accepts.
#[doc(hidden)]
#[derive(Debug)]
pub enum MaskData<'a> {
    /// `double` (`astMaskD`).
    D(&'a mut [f64], f64),
    /// `float` (`astMaskF`).
    F(&'a mut [f32], f32),
    /// `long int`, 64 bits wide where C's `long` is (`astMaskL`).
    L(&'a mut [i64], i64),
    /// `unsigned long int`, 64 bits wide where C's `long` is (`astMaskUL`).
    UL(&'a mut [u64], u64),
    /// `int` (`astMaskI`).
    I(&'a mut [i32], i32),
    /// `unsigned int` (`astMaskUI`).
    UI(&'a mut [u32], u32),
    /// `short int` (`astMaskS`).
    S(&'a mut [i16], i16),
    /// `unsigned short int` (`astMaskUS`).
    US(&'a mut [u16], u16),
    /// `signed char` (`astMaskB`).
    B(&'a mut [i8], i8),
    /// `unsigned char` (`astMaskUB`).
    UB(&'a mut [u8], u8),
}

impl MaskData<'_> {
    /// The letter C's `astMask<X>` names this element type with.
    fn suffix(&self) -> &'static str {
        match self {
            MaskData::D(..) => "D",
            MaskData::F(..) => "F",
            MaskData::L(..) => "L",
            MaskData::UL(..) => "UL",
            MaskData::I(..) => "I",
            MaskData::UI(..) => "UI",
            MaskData::S(..) => "S",
            MaskData::US(..) => "US",
            MaskData::B(..) => "B",
            MaskData::UB(..) => "UB",
        }
    }
}

/// The pixel bounds of a grid to mask, and the letter naming the element
/// type in C's `astMask<X>`.
#[derive(Clone, Copy)]
struct Grid<'a> {
    lbnd: &'a [i64],
    ubnd: &'a [i64],
    x: &'static str,
}

/// Applies `$f::<T>($data, $val, $($arg),*)` to whichever variant `$md` is.
macro_rules! dispatch {
    ($md:expr, $f:ident, $($arg:expr),*) => {
        match $md {
            MaskData::D(d, v) => $f($($arg,)* d, v),
            MaskData::F(d, v) => $f($($arg,)* d, v),
            MaskData::L(d, v) => $f($($arg,)* d, v),
            MaskData::UL(d, v) => $f($($arg,)* d, v),
            MaskData::I(d, v) => $f($($arg,)* d, v),
            MaskData::UI(d, v) => $f($($arg,)* d, v),
            MaskData::S(d, v) => $f($($arg,)* d, v),
            MaskData::US(d, v) => $f($($arg,)* d, v),
            MaskData::B(d, v) => $f($($arg,)* d, v),
            MaskData::UB(d, v) => $f($($arg,)* d, v),
        }
    };
}

/// An element type [`mask`] accepts: `f64`, `f32`, `i64`, `u64`, `i32`,
/// `u32`, `i16`, `u16`, `i8` or `u8`.
pub trait MaskValue: PixelValue {
    /// `data` and `val` as the [`MaskData`] variant for this type.
    #[doc(hidden)]
    fn mask_data(data: &mut [Self], val: Self) -> MaskData<'_>;
}

macro_rules! mask_value {
    ($($t:ty => $v:ident),* $(,)?) => {$(
        impl MaskValue for $t {
            fn mask_data(data: &mut [Self], val: Self) -> MaskData<'_> {
                MaskData::$v(data, val)
            }
        }
    )*};
}

mask_value!(
    f64 => D, f32 => F, i64 => L, u64 => UL, i32 => I,
    u32 => UI, i16 => S, u16 => US, i8 => B, u8 => UB,
);

/// Mask a region of a data grid: set to `val` every pixel of `data` that
/// is inside `region` (with `inside` true) or not inside it (with `inside`
/// false), leaving the other pixels unchanged.
///
/// The return value is the number of pixels set to `val`.
///
/// `data` is a grid with `lbnd.len()` dimensions, with pixel index bounds
/// `lbnd[j]..=ubnd[j]` on dimension `j`, so that it is
/// `ubnd[j] - lbnd[j] + 1` pixels long on that dimension.
/// Each pixel has unit extent on each dimension and an integer coordinate
/// at its center.
/// The data are stored with the index of the first dimension varying
/// fastest and that of the last slowest, as Fortran stores arrays.
///
/// `map` transforms positions in the coordinate system of `region` into
/// grid coordinates.
/// It must have as many inputs as `region` has axes, and as many outputs
/// as the grid has dimensions.
/// `None` means `region` is in grid coordinates already, as a
/// [`UnitMap`](crate::mappings::UnitMap) would.
///
/// A pixel is inside `region` when its center is; which side is inside
/// takes account of [`Negated`](Region::is_negated), and whether a pixel
/// whose center lies exactly on the boundary of the Region is inside it is
/// decided by [`Closed`](Region::is_closed).
/// Negating a Region does not change its Closed attribute, so the boundary
/// pixels of a closed Region are inside both the Region and its negation,
/// and masking the inside of a Region differs from masking the outside of
/// the corresponding negated Region at pixel centers on the boundary.
/// For a Region with no volume, such as a [`PointList`](crate::regions::PointList),
/// a pixel center would rarely fall inside it, so a pixel is taken to be
/// inside when any part of the Region falls in it: for a PointList, when
/// it contains at least one of the points.
///
/// # Errors
///
/// - [`ErrorCode::Dimin`] if `lbnd` and `ubnd` differ in length, or `data`
///   does not have one element per pixel of the grid.
/// - [`ErrorCode::Ngdin`] if `map` has the wrong number of inputs or
///   outputs, or, with no `map`, the grid does not have one dimension for
///   each axis of `region`.
/// - [`ErrorCode::Gbdin`] if a lower bound is above its upper bound.
/// - Otherwise passes on the errors of mapping `region` into grid
///   coordinates and of resampling the data through it.
///
/// # Examples
///
/// ```
/// use starlink_ast::frames::BasicFrameBuilder;
/// use starlink_ast::regions::{CircleBuilder, mask};
///
/// // The 3 x 3 pixels around (3, 3) have centers within 1.5 of it.
/// let frame = BasicFrameBuilder::new(2).build()?;
/// let circle = CircleBuilder::new(frame, vec![3.0, 3.0])?.radius(1.5).build()?;
/// let mut data = vec![0.0f32; 25];
/// let n = mask(&circle, None, true, &[1, 1], &[5, 5], &mut data, -1.0)?;
/// assert_eq!(n, 9);
/// assert_eq!(data.iter().filter(|&&v| v == -1.0).count(), 9);
/// # Ok::<(), starlink_ast::error::AstError>(())
/// ```
// C: `astMask<X>`, one function per element type; region.c `Mask<X>` and
// pointlist.c `Mask<X>`.
#[doc(alias = "astMask")]
pub fn mask<T: MaskValue>(
    region: &dyn Region,
    map: Option<&dyn Mapping>,
    inside: bool,
    lbnd: &[i64],
    ubnd: &[i64],
    data: &mut [T],
    val: T,
) -> AstResult<usize> {
    if ubnd.len() != lbnd.len() {
        return Err(AstError::new(
            ErrorCode::Dimin,
            format!(
                "astMask: {} lower bounds but {} upper bounds supplied",
                lbnd.len(),
                ubnd.len()
            ),
        ));
    }
    region.mask_data(map, inside, lbnd, ubnd, T::mask_data(data, val))
}

/// AST__DIMIN unless `data` has `npix` elements.
fn check_len<T>(data: &[T], npix: usize) -> AstResult<()> {
    if data.len() != npix {
        return Err(AstError::new(
            ErrorCode::Dimin,
            format!(
                "astMask: the data array has {} elements but the grid has {npix}",
                data.len()
            ),
        ));
    }
    Ok(())
}

/// The Region in grid coordinates and the number of pixels in the grid,
/// after the checks every `Mask<X>` makes (region.c and pointlist.c).
fn grid_region(
    region: &dyn Region,
    map: Option<&dyn Mapping>,
    lbnd: &[i64],
    ubnd: &[i64],
    x: &str,
) -> AstResult<(DynRegion, usize)> {
    let ndim = lbnd.len();
    let nax = region.naxes();
    let class = crate::regions::class_name(region.as_any());
    let s = |n: usize| if n == 1 { "" } else { "s" };
    let used = match map {
        Some(map) => {
            if map.nin() != nax {
                return Err(AstError::new(
                    ErrorCode::Ngdin,
                    format!(
                        "astMask{x}({class}): Bad number of mapping inputs ({}).\n\
                         The {class} given requires {nax} coordinate value{} to specify a \
                         position.",
                        map.nin(),
                        s(nax)
                    ),
                ));
            }
            if map.nout() != ndim {
                return Err(AstError::new(
                    ErrorCode::Ngdin,
                    format!(
                        "astMask{x}({class}): Bad number of mapping outputs ({}).\n\
                         The pixel grid requires {ndim} coordinate value{} to specify a \
                         position.",
                        map.nout(),
                        s(ndim)
                    ),
                ));
            }
            let grid = BasicFrameBuilder::new(ndim).domain("GRID").build()?;
            region.reg_map_region(map, &grid)?
        }
        None => {
            if ndim != nax || ndim < 1 {
                let mut message =
                    format!("astMask{x}({class}): Bad number of input grid dimensions ({ndim}).");
                if ndim != nax {
                    message += &format!(
                        "\nThe {class} given requires {nax} coordinate value{} to specify an \
                         input position.",
                        s(nax)
                    );
                }
                return Err(AstError::new(ErrorCode::Ngdin, message));
            }
            region.clone_region()
        }
    };
    for idim in 0..ndim {
        if lbnd[idim] > ubnd[idim] {
            return Err(AstError::new(
                ErrorCode::Gbdin,
                format!(
                    "astMask{x}({class}): Lower bound of input grid ({}) exceeds corresponding \
                     upper bound ({}).\nError in input dimension {}.",
                    lbnd[idim],
                    ubnd[idim],
                    idim + 1
                ),
            ));
        }
    }
    let npix = lbnd
        .iter()
        .zip(ubnd)
        .map(|(l, u)| (u - l + 1) as usize)
        .product();
    Ok((used, npix))
}

/// region.c `Mask<X>`, the default of [`Region::mask_data`].
pub(crate) fn region_mask(
    region: &dyn Region,
    map: Option<&dyn Mapping>,
    inside: bool,
    lbnd: &[i64],
    ubnd: &[i64],
    data: MaskData<'_>,
) -> AstResult<usize> {
    let grid = Grid {
        lbnd,
        ubnd,
        x: data.suffix(),
    };
    dispatch!(data, region_mask_x, region, map, inside, grid)
}

/// The most pixels of the Region's bounding box that [`region_mask_x`]
/// classifies in one call to `resample`, and so the size of each of the two
/// byte arrays it uses as workspace (region.c `MASK_CHUNK`).
const MASK_CHUNK: i64 = 262_144;

/// region.c `Mask<X>` for one element type.
///
/// Every pixel outside the Region's grid-coordinate bounding box (widened by
/// two pixels) is on the same side of the Region, so those are set together,
/// row by row, when the side being masked is the side the box's outside is
/// on. Within the box each pixel is classified by the Region as supplied,
/// never by its negation: an array of zeros is resampled through the Region
/// with nearest-neighbor interpolation and a bad value of one, a chunk of at
/// most [`MASK_CHUNK`] pixels at a time, and each pixel whose flag puts it
/// on the side being masked is set to `val`.
fn region_mask_x<T: PixelValue>(
    region: &dyn Region,
    map: Option<&dyn Mapping>,
    inside: bool,
    grid: Grid<'_>,
    data: &mut [T],
    val: T,
) -> AstResult<usize> {
    let Grid { lbnd, ubnd, x } = grid;
    let (used, npix) = grid_region(region, map, lbnd, ubnd, x)?;
    check_len(data, npix)?;
    let ndim = lbnd.len();

    // The bounding box in grid coordinates, as pixel bounds two pixels
    // wider each way and kept within the grid.
    let (lbndgd, ubndgd) = used.get_region_bounds()?;
    let mut lbndg = lbnd.to_vec();
    let mut ubndg = ubnd.to_vec();
    let mut npixg: i64 = 1;
    for idim in 0..ndim {
        if !is_bad(lbndgd[idim]) && !is_bad(ubndgd[idim]) {
            // The Region may have no limit on this axis, so each widened
            // bound is compared with the grid as a float, and converted to
            // an integer only when it falls inside the grid. A box that does
            // not reach the grid leaves no pixels inside it.
            let dlo = lbndgd[idim].round() - 2.0;
            let dhi = ubndgd[idim].round() + 2.0;
            if dlo > ubnd[idim] as f64 || dhi < lbnd[idim] as f64 {
                npixg = -1;
            } else {
                if dlo > lbnd[idim] as f64 {
                    lbndg[idim] = dlo as i64;
                }
                if dhi < ubnd[idim] as f64 {
                    ubndg[idim] = dhi as i64;
                }
            }
        }
        if npixg >= 0 {
            npixg *= ubndg[idim] - lbndg[idim] + 1;
        }
    }

    // Every pixel outside the box is on one side of the Region: inside it
    // if the Region is negated, and outside it otherwise. If that is the
    // side being masked, set those pixels now without consulting the Region.
    let fill_outside = inside == used.is_negated();
    if npixg <= 0 {
        if fill_outside {
            data.fill(val);
            return Ok(npix);
        }
        return Ok(0);
    }
    let mut result = 0;
    if fill_outside {
        // Visit each row of the array (a run of pixels along the first grid
        // axis) in turn, setting the parts of the row that lie outside the
        // box: the whole row if it misses the box on another axis, and
        // otherwise the pixels before and after the box on the first axis.
        let nx = (ubnd[0] - lbnd[0] + 1) as usize;
        let nrow = npix / nx;
        let mut pos = lbnd.to_vec();
        let mut c = 0;
        for _ in 0..nrow {
            let inbox = (1..ndim).all(|idim| lbndg[idim] <= pos[idim] && pos[idim] <= ubndg[idim]);
            let row = &mut data[c..c + nx];
            if !inbox {
                row.fill(val);
                result += nx;
            } else {
                row[..(lbndg[0] - lbnd[0]) as usize].fill(val);
                row[(ubndg[0] - lbnd[0] + 1) as usize..].fill(val);
                result += nx - (ubndg[0] - lbndg[0] + 1) as usize;
            }
            // Move on to the next row, wrapping round to the start of the
            // array on each axis that has reached its end.
            c += nx;
            for idim in 1..ndim {
                if pos[idim] < ubnd[idim] {
                    pos[idim] += 1;
                    break;
                }
                pos[idim] = lbnd[idim];
            }
        }
    }

    // The pixels within the box are classified by the Region itself. A
    // Region leaves the points inside it unchanged and makes the others bad,
    // so resampling an array of zeros through the Region with a bad value of
    // one flags each pixel as inside (zero) or outside (one). The Region is
    // not negated to find the inside, since Closed applies to the negated
    // Region too: a point on the boundary of a closed Region is inside both
    // the Region and its negation, and a point on the boundary of an open
    // Region is inside neither. The box is classified a chunk at a time so
    // that the workspace does not grow with the size of the box. Each chunk
    // is a whole number of planes of the box perpendicular to the last grid
    // axis (a run of pixels if the grid is 1-dimensional), the planes shared
    // as evenly as possible between the chunks.
    let last = ndim - 1;
    let ntot = ubndg[last] - lbndg[last] + 1;
    let nplane = npixg / ntot;
    let maxpl = (MASK_CHUNK / nplane).max(1);
    let nchunk = (ntot + maxpl - 1) / maxpl;
    let npixc = (nplane * ((ntot + nchunk - 1) / nchunk)) as usize;

    // `resample` simplifies the Mapping it is given when it resamples more
    // than 1024 pixels. If the box is split into chunks, simplify the Region
    // once here so that every chunk is classified by the same Region;
    // `resample` finds it already simplified and uses it as it is.
    let simplified = if nchunk > 1 {
        Some((used.as_ref() as &dyn Mapping).simplify()?)
    } else {
        None
    };
    let simple: &dyn Mapping = match &simplified {
        Some(m) => m.as_ref(),
        None => used.as_ref() as &dyn Mapping,
    };
    let zeros = vec![0_u8; npixc];
    let mut flags = vec![0_u8; npixc];
    let opts = ResampleOptions {
        interp: Interp::Nearest,
        params: &[],
        flags: ResampleFlags::default(),
        tol: 0.0,
        maxpix: 100,
    };

    // The change in vector index within the array for a step along each grid
    // axis; the first grid axis varies fastest.
    let mut stride = vec![1_i64; ndim];
    for idim in 1..ndim {
        stride[idim] = stride[idim - 1] * (ubnd[idim - 1] - lbnd[idim - 1] + 1);
    }
    // Each chunk spans the whole box on all but the last axis.
    let mut clbnd = lbndg.clone();
    let mut cubnd = ubndg.clone();
    let mut pos = vec![0_i64; ndim];
    for ichunk in 0..nchunk {
        clbnd[last] = lbndg[last] + (ichunk * ntot) / nchunk;
        cubnd[last] = lbndg[last] + ((ichunk + 1) * ntot) / nchunk - 1;
        let npixc = (nplane * (cubnd[last] - clbnd[last] + 1)) as usize;

        // Flag each pixel in the chunk as inside (zero) or outside (one) the
        // Region.
        resample(
            simple,
            &ResampleInput {
                lbnd: &clbnd,
                ubnd: &cubnd,
                data: &zeros[..npixc],
                var: None,
            },
            &mut ResampleOutput {
                lbnd: &clbnd,
                ubnd: &cubnd,
                region_lbnd: &clbnd,
                region_ubnd: &cubnd,
                data: &mut flags[..npixc],
                var: None,
            },
            &opts,
            1,
        )?;

        // The vector index within the array of the first pixel in the chunk.
        let mut ipix = 0_i64;
        for idim in 0..ndim {
            pos[idim] = clbnd[idim];
            ipix += (clbnd[idim] - lbnd[idim]) * stride[idim];
        }
        // Visit each pixel in the chunk, setting those that are to be masked,
        // then move on to the next pixel, wrapping round to the start of the
        // chunk on each axis that has reached its end.
        for &flag in &flags[..npixc] {
            if (flag == 0) == inside {
                data[ipix as usize] = val;
                result += 1;
            }
            for idim in 0..ndim {
                if pos[idim] < cubnd[idim] {
                    pos[idim] += 1;
                    ipix += stride[idim];
                    break;
                }
                ipix -= (pos[idim] - clbnd[idim]) * stride[idim];
                pos[idim] = clbnd[idim];
            }
        }
    }
    Ok(result)
}

/// pointlist.c `Mask<X>`: the pixels the PointList's points fall in are
/// set when masking its inside (or, if it is negated, its outside), and
/// every other pixel otherwise. A point whose pixel is outside the grid is
/// ignored, as C does since upstream ba5a6199 (before which C wrote beyond
/// the array). The count is the number of points inside the grid, or the
/// number of pixels less that.
pub(crate) fn pointlist_mask(
    region: &dyn Region,
    map: Option<&dyn Mapping>,
    inside: bool,
    lbnd: &[i64],
    ubnd: &[i64],
    data: MaskData<'_>,
) -> AstResult<usize> {
    let grid = Grid {
        lbnd,
        ubnd,
        x: data.suffix(),
    };
    dispatch!(data, pointlist_mask_x, region, map, inside, grid)
}

/// pointlist.c `Mask<X>` for one element type.
fn pointlist_mask_x<T: Copy>(
    region: &dyn Region,
    map: Option<&dyn Mapping>,
    inside: bool,
    grid: Grid<'_>,
    data: &mut [T],
    val: T,
) -> AstResult<usize> {
    let Grid { lbnd, ubnd, x } = grid;
    let (used, npix) = grid_region(region, map, lbnd, ubnd, x)?;
    check_len(data, npix)?;
    let ndim = lbnd.len();
    let points = used.to_current_frame(used.base_points()?)?;

    // The index in the vectorized array of each point's pixel, if inside.
    let iv: Vec<Option<usize>> = (0..points.npoint())
        .map(|ip| {
            let mut ii = 0usize;
            let mut stride = 1usize;
            for (idim, &v) in points.point(ip).iter().enumerate().take(ndim) {
                let g = v.round();
                if is_bad(v) || g < lbnd[idim] as f64 || g > ubnd[idim] as f64 {
                    return None;
                }
                ii += (g as i64 - lbnd[idim]) as usize * stride;
                stride *= (ubnd[idim] - lbnd[idim] + 1) as usize;
            }
            Some(ii)
        })
        .collect();
    let nvalid = iv.iter().flatten().count();

    if inside != used.is_negated() {
        for &i in iv.iter().flatten() {
            data[i] = val;
        }
        Ok(nvalid)
    } else {
        let mut keep = vec![false; npix];
        for &i in iv.iter().flatten() {
            keep[i] = true;
        }
        for (d, &k) in data.iter_mut().zip(&keep) {
            if !k {
                *d = val;
            }
        }
        Ok(npix - nvalid)
    }
}
