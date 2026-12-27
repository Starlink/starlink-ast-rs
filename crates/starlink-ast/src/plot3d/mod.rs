// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Plot3Ds: FrameSets that annotate a 3-D coordinate system on a 3-D
//! graphics device.
//!
//! A [`Plot3D`] joins a 3-D graphics coordinate system to the coordinate
//! systems of a Frame or FrameSet with three axes, as a [`Plot`] joins a 2-D
//! one to a 2-D Frame. Its base Frame has the Domain `GRAPHICS` and three
//! axes, mapped linearly onto a box in the base Frame of the Frame or
//! FrameSet it was built from, and its current Frame is that FrameSet's
//! current Frame.
//!
//! Inside it are three ordinary 2-D Plots, one for each pair of graphics
//! axes, each drawn on a face of the graphics box: the XY Plot on a face of
//! constant z, the XZ Plot on one of constant y and the YZ Plot on one of
//! constant x. Each 3-D world axis is shared by two of them, and one of the
//! two is chosen to label it. [`Plot3D::plane`] and [`Plot3D::plane_mut`]
//! reach each Plot.
//!
//! The Frame or FrameSet must have world axes that can be split into a pair
//! that depends only on two of the base Frame's axes and a third that
//! depends only on the remaining one, as a spectral cube's sky and spectral
//! axes do.
//!
//! A Plot3D is a FrameSet in every respect, as a Plot is, but it transforms
//! points exactly as its FrameSet does: unlike a Plot's, its results are not
//! normalised in the current Frame.
//!
//! A Plot3D draws on a 3-D graphics system, a [`Grf3d`], through
//! [`Draw3d`]: its border on the three faces of the graphics box that meet
//! at the root corner, each through the face's inner Plot, and text and
//! markers in the plane its [`norm`](Plot3D::norm) gives.
//!
//! Four [`Frame`] methods that return nothing,
//! [`set_active_unit`](Frame::set_active_unit),
//! [`store_use_defs`](Frame::store_use_defs), `set_frame_flags` and
//! `apply_axis_overlay`, bring the inner Plots up to date after their change
//! as the Plot3D's other setters do, but have no way to report an error in
//! doing so: such an error is dropped, and the inner Plots may be left as
//! they were before the change.
//!
//! When drawing text or markers fails, the graphics style the Plot3D set for
//! them is put back before the error is returned, where the C library
//! leaves it set. Building a Plot3D, or bringing its inner Plots up to date,
//! makes no graphics calls, where the C library sets and restores styles on
//! its linked graphics while finding the inner Plots' default edges. Those
//! edges, and the defaults a grid chooses that the attribute strings give
//! for attributes not set, are found by grids that draw nothing and measure
//! text as [`LogGrf3d`](crate::grf::LogGrf3d) does at its default scale of
//! 200 mm per world unit, whatever graphics the Plot3D is later drawn
//! through: a default found this way can differ from the one a grid drawn
//! at another scale uses.
//!
//! A Plot3D has every attribute of a Plot, by the same accessors, with the
//! per-axis ones taking world axes 1 to 3. Setting one sets it on the Plot3D
//! and on the inner Plots that draw what it controls: a per-axis attribute
//! on the two Plots that show the axis, or on the one that labels it, an
//! element style on the elements of the same axis in the Plots that show it,
//! and the others on all three. A per-axis attribute the Plot3D has no value
//! for reads as the labelling Plot's. Edge, LabelAt, Centre, DrawTitle,
//! TitleGap, TextGapType and Grf stay with the Plot3D. Its own attributes
//! are [`RootCorner`](Plot3D::root_corner), the corner of the graphics box
//! at which the annotated edges meet, and [`Norm`](Plot3D::norm), the normal
//! of the plane text and markers are drawn on.
//!
//! ```
//! use starlink_ast::frames::BasicFrameBuilder;
//! use starlink_ast::plot3d::{Plane, Plot3D, RootCorner};
//!
//! let cube = BasicFrameBuilder::new(3).build().unwrap();
//! let mut p3d =
//!     Plot3D::new(&cube, [0.0, 0.0, 0.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 10.0, 20.0, 30.0])
//!         .unwrap();
//! // World axis 3 is shown by the XZ and YZ Plots, as their axis 2.
//! p3d.set_min_tick(3, 5).unwrap();
//! assert_eq!(p3d.plane(Plane::Xz).min_tick(2).unwrap(), 5);
//! assert_eq!(p3d.plane(Plane::Yz).min_tick(2).unwrap(), 5);
//! assert_eq!(p3d.plane(Plane::Xy).min_tick(2).unwrap(), 1);
//! p3d.set_root_corner("ULU".parse::<RootCorner>().unwrap()).unwrap();
//! assert_eq!(p3d.root_corner().to_string(), "ULU");
//! assert_eq!(p3d.norm(3).unwrap(), 1.0);
//! ```
// C: plot3d.c. Classification of astInitPlot3DVtab (CLAUDE.md, "Before
// porting a class"):
//
// - Architecture, Plot3D's drawing seam, at C's granularity in draw.rs:
//   the Plot overrides Border, Text and Mark, ported there as Draw3d's
//   draw_border, draw_text and draw_mark, and Grid, ported as draw_grid.
//   Plot's RegionOutline, which reaches these overrides through the vtab,
//   is Plot3D's own draw_region_outline.
// - Refused: PolyCurve, BoundingBox, GridLine, Curve, GenCurve, Clip and
//   SetTickValues report an error on a C Plot3D. They do not exist on the
//   Rust Plot3D at all.
// - C-ABI or graphics routing: GrfSet, GrfPush, GrfPop, GetGrfContext,
//   ManageLock, the Plot3D* grf callbacks registered on each inner Plot
//   (Plot3DAttr, Plot3DCap, Plot3DFlush, Plot3DLine, Plot3DMark, Plot3DQch,
//   Plot3DScales, Plot3DText, Plot3DTxExt) with Set3DGrf, which registers
//   them and stores the plane, the constant coordinate (Gcon) and the
//   RootCorner in each Plot's Grf context KeyMap, and Attr3D, registered on
//   the Plot part. They are replaced by face.rs's FaceGrf, a per-face Grf
//   adapter, which works out the plane and the constant coordinate from the
//   graphics box and the root corner, and PartGrf, the Plot part's, which
//   passes on style attributes alone.
// - Architecture, ported here: the Mapping Transform override (the
//   FrameSet's Mapping, with no normalisation or clipping). The FrameSet
//   overrides SetCurrent, ClearCurrent and RemoveFrame, which keep the inner
//   Plots in step, are architecture of the same stage.
// - Ceremony: Equal, Cast, GetObjSize, Clear, VSet, the string
//   Get/Set/Test/ClearAttrib dispatch, and the per-attribute accessors that
//   replace Plot's (MinTick ... Size, RootCorner, Norm), which become typed
//   accessors; Copy, Delete, Dump and the loader, which become Clone, Drop and
//   the Native serialization.

mod attrs;
mod draw;
mod face;
mod forward;
mod serial;
mod split;

pub use draw::Draw3d;

use std::fmt;
use std::str::FromStr;

use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::frames::{BasicFrameBuilder, DynFrame, Frame, FrameRef, FrameSet};
use crate::grf::model3d::{Attr3d, DEFAULT_MM_PER_WORLD, char_height, text_extent};
use crate::grf::{Grf3d, GrfAttr, GrfCap, GrfPrimitive, Justification, TextBox3d};
use crate::mappings::{DynMapping, Mapping, PermMap, ViaSimplify, WinMap};
use crate::plot::Plot;

/// One of the three planes of a Plot3D's graphics box, each spanned by two
/// graphics axes and drawn by one of its inner Plots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Plane {
    /// The plane of the x and y graphics axes, drawn on a face of constant z.
    Xy,
    /// The plane of the x and z graphics axes, drawn on a face of constant y.
    Xz,
    /// The plane of the y and z graphics axes, drawn on a face of constant x.
    Yz,
}

impl Plane {
    /// C's identifier for the plane, which a dump records.
    // C: the XY, XZ and YZ macros (plot3d.c:193).
    pub(crate) fn code(self) -> i32 {
        match self {
            Plane::Xy => 1,
            Plane::Xz => 2,
            Plane::Yz => 3,
        }
    }

    /// The plane C's identifier names.
    pub(crate) fn from_code(code: i32) -> Option<Plane> {
        match code {
            1 => Some(Plane::Xy),
            2 => Some(Plane::Xz),
            3 => Some(Plane::Yz),
            _ => None,
        }
    }
}

/// Which end of a graphics axis a [`RootCorner`] is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Limit {
    /// The lower limit of the axis.
    Lower,
    /// The upper limit of the axis.
    Upper,
}

/// The corner of a Plot3D's graphics box at which the three annotated edges
/// meet: the limit of the box at that corner on each graphics axis.
///
/// It is written as three letters, `L` for the lower limit and `U` for the
/// upper, for the x, y and z axes in turn: `"LLL"` is the corner at the
/// lower limit of every axis, and `"ULU"` the corner at the upper x and z
/// limits and the lower y limit.
///
/// # Examples
///
/// ```
/// use starlink_ast::plot3d::{Limit, RootCorner};
///
/// let corner: RootCorner = "ulu".parse().unwrap();
/// assert_eq!(corner.y, Limit::Lower);
/// assert_eq!(corner.to_string(), "ULU");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RootCorner {
    /// The corner's limit on the x axis.
    pub x: Limit,
    /// The corner's limit on the y axis.
    pub y: Limit,
    /// The corner's limit on the z axis.
    pub z: Limit,
}

impl RootCorner {
    /// The corner at the lower limit of every axis.
    pub const LLL: RootCorner = RootCorner {
        x: Limit::Lower,
        y: Limit::Lower,
        z: Limit::Lower,
    };

    /// The corner's three letters.
    // C: RootCornerString (plot3d.c:5601).
    pub fn letters(&self) -> &'static str {
        const LETTERS: [&str; 8] = ["LLL", "ULL", "LUL", "UUL", "LLU", "ULU", "LUU", "UUU"];
        LETTERS[self.bits() as usize]
    }

    /// C's integer form: bit 0 set for the upper x limit, bit 1 for the
    /// upper y limit and bit 2 for the upper z limit.
    pub(crate) fn bits(&self) -> i32 {
        let bit = |l: Limit, b: i32| if l == Limit::Upper { b } else { 0 };
        bit(self.x, 1) | bit(self.y, 2) | bit(self.z, 4)
    }

    /// The corner C's integer form names, if it is 0 to 7.
    pub(crate) fn from_bits(bits: i32) -> Option<RootCorner> {
        if !(0..=7).contains(&bits) {
            return None;
        }
        let limit = |b: i32| {
            if bits & b != 0 {
                Limit::Upper
            } else {
                Limit::Lower
            }
        };
        Some(RootCorner {
            x: limit(1),
            y: limit(2),
            z: limit(4),
        })
    }
}

impl fmt::Display for RootCorner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.letters())
    }
}

impl FromStr for RootCorner {
    type Err = AstError;

    /// Read a corner from its three letters, in either case.
    ///
    /// # Errors
    ///
    /// `ErrorCode::Attin` when the text is not one of the eight corners.
    // C: RootCornerInt (plot3d.c:5526), which compares with astChrMatch, and
    // the error SetAttrib (plot3d.c:5836) reports for a value it does not
    // know. C prints that value from one character before the setting
    // (c-library-quirks.md); the port gives the value.
    fn from_str(s: &str) -> AstResult<RootCorner> {
        (0..8)
            .filter_map(RootCorner::from_bits)
            .find(|c| s.eq_ignore_ascii_case(c.letters()))
            .ok_or_else(|| {
                AstError::new(
                    ErrorCode::Attin,
                    format!(
                        "astSetAttrib(Plot3D): Unusable value \"{s}\" given for attribute \
                         RootCorner."
                    ),
                )
            })
    }
}

/// A FrameSet whose base Frame is a 3-D graphics coordinate system, with a
/// 2-D Plot for each plane of its graphics box.
///
/// See the [module documentation](self).
///
/// # Examples
///
/// ```
/// use starlink_ast::frames::{BasicFrameBuilder, Frame};
/// use starlink_ast::mappings::Mapping;
/// use starlink_ast::plot3d::{Plane, Plot3D};
///
/// // A 3-D Frame drawn in the graphics box 0 to 1 on each axis, with the
/// // corners of the box at (0, 0, 0) and (10, 20, 30).
/// let cube = BasicFrameBuilder::new(3).build().unwrap();
/// let p3d = Plot3D::new(&cube, [0.0, 0.0, 0.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 10.0, 20.0, 30.0])
///     .unwrap();
/// assert_eq!(Frame::as_frameset(&p3d).unwrap().nframe(), 2);
/// assert_eq!(p3d.plane(Plane::Xz).frameset().nframe(), 3);
/// let out = p3d
///     .transform(&starlink_ast::coords::PointSet::from_rows([[0.5, 0.5, 0.5]]), true)
///     .unwrap();
/// assert_eq!(out.point(0), &[5.0, 10.0, 15.0]);
/// ```
#[derive(Debug)]
pub struct Plot3D {
    /// The Plot part: a Plot whose FrameSet holds the 3-D graphics Frame and
    /// the Frames of the FrameSet the Plot3D was built from.
    plot: Plot,
    /// The Plot drawn on a face of constant z.
    plot_xy: Plot,
    /// The Plot drawn on a face of constant y.
    plot_xz: Plot,
    /// The Plot drawn on a face of constant x.
    plot_yz: Plot,
    /// The index of the original base Frame of the FrameSet.
    pix_frame: usize,
    /// C's identifier of the Plane spanned by two connected world axes.
    base_plot: i32,
    /// For each world axis, the identifier of the Plane of the Plot that
    /// labels it (`[0]`) and of the other Plot that has it (`[1]`).
    // C: axis_plot1 and axis_plot2, kept as C's integers because a dump
    // records them.
    axis_plot: [[i32; 3]; 2],
    /// The 0-based index of each world axis within the Plots of
    /// `axis_plot`.
    // C: axis_index1 and axis_index2.
    axis_index: [[i32; 3]; 2],
    /// The RootCorner attribute, if set.
    root_corner: Option<RootCorner>,
    /// The Norm attribute, each component if set.
    norm: [Option<f64>; 3],
    /// The graphics box: lower x, y and z, then upper x, y and z.
    gbox: [f64; 6],
    /// Whether the attribute setters and clearers leave bringing the inner
    /// Plots up to date to their caller, as while a string of settings or of
    /// names to clear is applied, after which the Plots are brought up to
    /// date once.
    // C: plot3d.c VSet and Clear run UpdatePlots once, after the parent's
    // VSet or Clear has applied every setting; its accessors do not.
    defer_update: bool,
}

// A copy starts with its inner-Plot updates running: `defer_update` belongs
// to a string of settings being applied to the original, not to the value.
impl Clone for Plot3D {
    fn clone(&self) -> Self {
        Plot3D {
            plot: self.plot.clone(),
            plot_xy: self.plot_xy.clone(),
            plot_xz: self.plot_xz.clone(),
            plot_yz: self.plot_yz.clone(),
            pix_frame: self.pix_frame,
            base_plot: self.base_plot,
            axis_plot: self.axis_plot,
            axis_index: self.axis_index,
            root_corner: self.root_corner,
            norm: self.norm,
            gbox: self.gbox,
            defer_update: false,
        }
    }
}

/// Whether a value is bad as C's `astISBAD` tests it: the bad value or not
/// finite.
fn is_bad(v: f64) -> bool {
    v == BAD_VALUE || !v.is_finite()
}

/// A FrameSet holding back its remappings, which it carries out as they are
/// asked for again once this is dropped, so that a panic in the code
/// holding them back does not leave them held back.
struct DeferredRemaps<'a>(&'a mut FrameSet);

impl<'a> DeferredRemaps<'a> {
    fn start(fs: &'a mut FrameSet) -> Self {
        fs.defer_remaps();
        DeferredRemaps(fs)
    }
}

impl Drop for DeferredRemaps<'_> {
    fn drop(&mut self) {
        self.0.take_deferred_remaps();
    }
}

impl Plot3D {
    /// A Plot3D of `frame`, which may be any Frame with at least three axes,
    /// a FrameSet whose base Frame has at least three, a Region, or another
    /// Plot3D.
    ///
    /// `graphbox` is the plotting volume in graphics coordinates, as `[x1,
    /// y1, z1, x2, y2, z2]`, two opposite corners of a box. `basebox` gives
    /// the coordinates in the base Frame of `frame` (the Frame itself, for a
    /// Frame) that those two corners have, so that the graphics box maps
    /// linearly onto that box.
    ///
    /// A base Frame with more than three axes is reduced to its first three,
    /// the others being taken as zero. A Plot3D built from a Plot3D keeps
    /// its Frames, the old graphics Frame among them, and clears the Domain
    /// of Frames whose Domain was `GRAPHICS`.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Naxin` when the base Frame has fewer than three axes.
    /// - `ErrorCode::Badbx` when a corner of the graphics box is bad or not
    ///   finite, the graphics box has no extent on an axis, or a corner of
    ///   the base box is bad or not finite.
    /// - `ErrorCode::Threedfset` when the world axes cannot be split into a
    ///   pair and a single axis that each depend on their own base Frame
    ///   axes.
    #[doc(alias = "astPlot3D")]
    // C: astInitPlot3D_ (plot3d.c:7867).
    pub fn new(frame: &dyn Frame, graphbox: [f32; 6], basebox: [f64; 6]) -> AstResult<Self> {
        let (fset, mess) = if let Some(p3d) = frame.as_any().downcast_ref::<Plot3D>() {
            // C: astFrameSet of the Plot3D, then astCopy of that FrameSet.
            let mut fs = FrameSet::new(Box::new(p3d.plot.frameset().clone()));
            // C walks astGetFrame( fset, i ) for i from 0, which is the base
            // Frame, to one less than the number of Frames, so the last Frame
            // is never examined, as astInitPlot_ does (c-library-quirks.md).
            let base = fs.base_index();
            let indices = std::iter::once(base).chain(1..fs.nframe());
            for i in indices {
                let f = fs.frame_mut(FrameRef::Index(i))?;
                if f.domain() == "GRAPHICS" {
                    f.clear_domain()?;
                }
            }
            (fs, "base Frame of the supplied Plot3D")
        } else if let Some(fs) = frame.as_frameset() {
            (
                split::fset_3d(fs.clone())?,
                "base Frame of the supplied FrameSet",
            )
        } else {
            (
                split::fset_3d(FrameSet::new(frame.snapshot()))?,
                "supplied Frame",
            )
        };
        let class = match frame.as_frameset() {
            Some(_) if frame.as_any().is::<Plot>() => "Plot",
            _ => "FrameSet",
        };
        Self::construct(fset, mess, class, graphbox, basebox)
    }

    /// A Plot3D of a default 3-D Frame, as [`new`](Plot3D::new) with no
    /// Frame.
    ///
    /// # Errors
    ///
    /// As for [`new`](Plot3D::new).
    // C: astInitPlot3D_ with a NULL Frame.
    pub fn default_frame(graphbox: [f32; 6], basebox: [f64; 6]) -> AstResult<Self> {
        let frame = BasicFrameBuilder::new(3).build()?;
        Self::construct(
            FrameSet::new(Box::new(frame)),
            "default 3-d Frame",
            "FrameSet",
            graphbox,
            basebox,
        )
    }

    /// The Plot3D C's constructor gives: initialised, then given its
    /// attribute settings with `astVSet`, which a Plot3D overrides to bring
    /// its inner Plots up to date afterwards. With no settings, that is all
    /// it does.
    // C: astPlot3D_ (plot3d.c:7734) and VSet (plot3d.c:7230).
    fn construct(
        fset: FrameSet,
        mess: &str,
        class: &str,
        graphbox: [f32; 6],
        basebox: [f64; 6],
    ) -> AstResult<Self> {
        let mut new = Self::init(fset, mess, class, graphbox, basebox)?;
        new.update_plots()?;
        Ok(new)
    }

    /// The rest of `astInitPlot3D_`, once the FrameSet to annotate is known.
    /// `class` is the class of that FrameSet, which an error names.
    fn init(
        mut fset: FrameSet,
        mess: &str,
        class: &str,
        graphbox: [f32; 6],
        basebox: [f64; 6],
    ) -> AstResult<Self> {
        // C reports each fault it finds and carries on, testing the zero
        // size only if nothing is wrong so far; its status is the last error
        // reported. The port returns that status with the first message.
        let mut faults: Vec<(ErrorCode, String)> = Vec::new();
        let naxes = fset.base().naxes();
        if naxes != 3 {
            faults.push((
                ErrorCode::Naxin,
                format!(
                    "astInitPlot3D(Plot3D): Number of axes ({naxes}) in the {mess} is invalid - \
                     this number should be 3."
                ),
            ));
        }
        let g = graphbox;
        if g.iter().any(|&v| is_bad(f64::from(v))) {
            faults.push((
                ErrorCode::Badbx,
                "astInitPlot3D(Plot3D): The plotting volume has undefined limits in the \
                 graphics world coordinate system."
                    .to_string(),
            ));
        }
        if faults.is_empty() && (g[3] == g[0] || g[4] == g[1] || g[5] == g[2]) {
            faults.push((
                ErrorCode::Badbx,
                "astInitPlot3D(Plot3D): The plotting volume has zero size in the graphics \
                 world coordinate system."
                    .to_string(),
            ));
        }
        if basebox.iter().any(|&v| is_bad(v)) {
            faults.push((
                ErrorCode::Badbx,
                "astInitPlot3D(Plot3D): The limits of the Plot3D are undefined or bad.".to_string(),
            ));
        }
        if let Some((code, _)) = faults.last() {
            let mut err = AstError::new(*code, faults[0].1.clone());
            for (_, message) in &faults[1..] {
                err = err.with_context(message.clone());
            }
            return Err(err);
        }

        // The Frame that describes the graphics world coordinate system.
        let mut graphicsframe = BasicFrameBuilder::new(3).build()?;
        graphicsframe.set_domain("GRAPHICS");
        graphicsframe.set_title("Graphical Coordinates");

        // The Plot part starts as a 2-D Plot of a default Frame, with dummy
        // boxes, as C initialises the parent class.
        let mut plot = Plot::default_frame([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0])?;

        // Remove every Frame but the base (2-D graphics) Frame, by removing
        // the first Frame repeatedly and stepping past the base Frame when
        // it reaches index 1.
        let nfrm = plot.frameset().nframe();
        let mut i = 1;
        for _ in 0..nfrm {
            if i > 1 || plot.frameset().base_index() != 1 {
                plot.remove_frame(FrameRef::Index(i))?;
            } else {
                i = 2;
            }
        }

        // Add the 3-D graphics Frame, joined to the 2-D one by a PermMap,
        // and remove the 2-D one, leaving the 3-D graphics Frame alone at
        // index 1.
        let map = PermMap::with_null_perms(2, None, 3, None, &[])?;
        plot.add_frame(FrameRef::Index(1), Box::new(map), Box::new(graphicsframe))?;
        plot.remove_frame(FrameRef::Index(1))?;

        // The current (physical) and base (pixel) Frames of the FrameSet,
        // and its base Frame made current for the while.
        let bi = fset.base_index();
        let ci = fset.current_index();
        fset.set_current(FrameRef::Index(bi))?;

        let gbox = graphbox.map(f64::from);

        // The base Frame of the FrameSet is mapped linearly onto the
        // graphics Frame, the base box onto the graphics box.
        let map = WinMap::from_corners(&gbox[0..3], &gbox[3..6], &basebox[0..3], &basebox[3..6])?;
        plot.add_frame(FrameRef::Index(1), Box::new(map), Box::new(fset.clone()))?;
        plot.set_current(FrameRef::Index(ci + 1))?;
        let pix_frame = bi + 1;
        fset.set_current(FrameRef::Index(ci))?;

        // The inner Plots start as C's null pointers do, standing for
        // nothing: create_plots replaces each.
        let placeholder = plot.clone();
        let mut new = Plot3D {
            plot,
            plot_xy: placeholder.clone(),
            plot_xz: placeholder.clone(),
            plot_yz: placeholder,
            pix_frame,
            base_plot: 0,
            axis_plot: [[0; 3]; 2],
            axis_index: [[0; 3]; 2],
            root_corner: None,
            norm: [None; 3],
            gbox,
            defer_update: false,
        };
        new.create_plots(&fset, class, graphbox, basebox)?;

        // The Plot part's graphics go through the Plot3D's: C registers
        // Attr3D and sets Grf. Set3DGrf's registrations on the inner Plots
        // are made by the per-face adapter when drawing.
        new.plot.set_grf(true);

        // Each inner Plot labels its edges for the default root corner, at
        // the lower limit of every axis.
        new.change_root_corner(RootCorner::LLL, RootCorner::LLL)?;
        Ok(new)
    }

    /// Split the FrameSet into the three 2-D FrameSets of the planes of the
    /// graphics box and make a Plot of each, set up to label the axes it is
    /// chosen to label, assuming the default root corner.
    ///
    /// Each Plot has three Frames: the 2-D graphics Frame (the base Frame),
    /// a Frame of two of the axes of the FrameSet's base Frame, and the
    /// current Frame, of two of the axes of its current Frame.
    // C: CreatePlots (plot3d.c:2514).
    fn create_plots(
        &mut self,
        fset: &FrameSet,
        class: &str,
        gbox: [f32; 6],
        bbox: [f64; 6],
    ) -> AstResult<()> {
        let split = split::split_frameset(fset, class)?;
        let [fsetxy, fsetxz, fsetyz] = &split.fsets;

        // Each Plot is pasted on its face so that, seen from outside the
        // graphics box, its first axis increases left to right and its
        // second bottom to top: the first pair of each box is the Plot's
        // lower left corner and the second its upper right.
        let graphbox2d = [gbox[3], gbox[1], gbox[0], gbox[4]];
        let basebox2d = [bbox[3], bbox[1], bbox[0], bbox[4]];
        self.plot_xy = Plot::new(fsetxy, graphbox2d, basebox2d)?;
        split::set_plot_attr(&mut self.plot_xy, Plane::Xy, split.label[0])?;

        let graphbox2d = [gbox[0], gbox[2], gbox[3], gbox[5]];
        let basebox2d = [bbox[0], bbox[2], bbox[3], bbox[5]];
        self.plot_xz = Plot::new(fsetxz, graphbox2d, basebox2d)?;
        split::set_plot_attr(&mut self.plot_xz, Plane::Xz, split.label[1])?;

        let graphbox2d = [gbox[4], gbox[2], gbox[1], gbox[5]];
        let basebox2d = [bbox[4], bbox[2], bbox[1], bbox[5]];
        self.plot_yz = Plot::new(fsetyz, graphbox2d, basebox2d)?;
        split::set_plot_attr(&mut self.plot_yz, Plane::Yz, split.label[2])?;

        // Which two Plots have each world axis, at which of their axes.
        self.store_axis_info(split.label, split.wcs);

        // The Plot that spans two connected world axes.
        self.base_plot = split.base_plane.code();
        Ok(())
    }

    /// The FrameSet this Plot3D is.
    ///
    /// There is no mutable counterpart: a change made to the FrameSet
    /// directly would not reach the inner Plots, which the Plot3D's own
    /// setters bring up to date.
    pub fn frameset(&self) -> &FrameSet {
        self.plot.frameset()
    }

    /// The inner Plot of `plane`.
    pub fn plane(&self, plane: Plane) -> &Plot {
        match plane {
            Plane::Xy => &self.plot_xy,
            Plane::Xz => &self.plot_xz,
            Plane::Yz => &self.plot_yz,
        }
    }

    /// The inner Plot of `plane`, mutably.
    ///
    /// Attributes set on it apply to that Plot alone, as an attribute name
    /// with a plane suffix (`Colour_XY`) does in the C library.
    ///
    /// An attribute set through it bypasses nothing that a plane suffix
    /// does not also bypass, but a change made through the returned Plot is
    /// not followed by the update a Plot3D's own setters run: the Plot3D's
    /// Plot part and its record of which inner Plot shows each axis are not
    /// worked out again from it. The Plot's Frames and Mappings, which that
    /// update builds and expects to find, should be left as they are.
    pub fn plane_mut(&mut self, plane: Plane) -> &mut Plot {
        match plane {
            Plane::Xy => &mut self.plot_xy,
            Plane::Xz => &mut self.plot_xz,
            Plane::Yz => &mut self.plot_yz,
        }
    }

    /// The graphics box, as `[x1, y1, z1, x2, y2, z2]`, the two corners it
    /// was given.
    ///
    /// A Native dump does not hold the box: a Plot3D read from one gives
    /// the box its inner Plots were built with, which is the same.
    pub fn graphics_box(&self) -> [f64; 6] {
        self.gbox
    }

    /// The index in the Plot3D of the base Frame of the Frame or FrameSet it
    /// was built from.
    pub fn pix_frame(&self) -> usize {
        self.pix_frame
    }

    /// Select the current Frame, as [`FrameSet::set_current`] does, and
    /// bring the inner Plots up to date with it.
    ///
    /// Each inner Plot then shows the pair of axes of the new current Frame
    /// for its plane, labelled for the root corner.
    ///
    /// # Errors
    ///
    /// - As for [`FrameSet::set_current`].
    /// - `ErrorCode::Threedfset` when the axes of the new current Frame
    ///   cannot be split into a pair and a single axis that each depend on
    ///   their own axes of the pixel Frame. The Frame is current all the
    ///   same, but the inner Plots are left as they were.
    #[doc(alias = "Current")]
    // C: SetCurrent (plot3d.c:5878), the FrameSet's then UpdatePlots.
    pub fn set_current(&mut self, which: FrameRef) -> AstResult<()> {
        self.plot.set_current(which)?;
        self.update_plots()
    }

    /// Clear the Current attribute, as [`FrameSet::clear_current`] does, and
    /// bring the inner Plots up to date with the new current Frame, the last
    /// Frame.
    ///
    /// # Errors
    ///
    /// As for [`set_current`](Plot3D::set_current), on the new current
    /// Frame.
    #[doc(alias = "Current")]
    // C: ClearCurrent (plot3d.c:2424), the FrameSet's then UpdatePlots.
    pub fn clear_current(&mut self) -> AstResult<()> {
        self.plot.frameset_mut().clear_current();
        self.update_plots()
    }

    /// Select the base Frame, as [`FrameSet::set_base`] does.
    ///
    /// The Mapping onto the graphics box stays that of the pixel Frame
    /// ([`pix_frame`](Plot3D::pix_frame)), and the inner Plots are
    /// unchanged.
    ///
    /// # Errors
    ///
    /// As for [`FrameSet::set_base`].
    #[doc(alias = "Base")]
    // C: neither Plot3D nor Plot overrides SetBase; this is the FrameSet's,
    // through the Plot part.
    pub fn set_base(&mut self, which: FrameRef) -> AstResult<()> {
        self.plot.set_base(which)
    }

    /// Add a Frame, as [`FrameSet::add_frame`] does, and bring the inner
    /// Plots up to date with it as the new current Frame.
    ///
    /// Adding axes to every Frame ([`FrameRef::AllFrames`]) leaves the
    /// current Frame, and the inner Plots, as they were.
    ///
    /// # Errors
    ///
    /// - As for [`FrameSet::add_frame`].
    /// - As for [`set_current`](Plot3D::set_current), on the new Frame,
    ///   which is added all the same.
    #[doc(alias = "astAddFrame")]
    // C: neither Plot3D nor Plot overrides AddFrame. The FrameSet's makes the
    // new Frame current with astSetCurrent through the vtab, which is
    // Plot3D's SetCurrent and so runs UpdatePlots; appending axes to every
    // Frame (AppendAxes) does not.
    pub fn add_frame(
        &mut self,
        anchor: FrameRef,
        map: DynMapping,
        new_frame: DynFrame,
    ) -> AstResult<()> {
        let appends = matches!(anchor, FrameRef::AllFrames);
        self.plot.add_frame(anchor, map, new_frame)?;
        if appends {
            return Ok(());
        }
        self.update_plots()
    }

    /// Merge the Frames of `other` into the Plot3D, as
    /// [`FrameSet::add_frameset`] does, and bring the inner Plots up to date
    /// with the current Frame of `other`, which becomes the current Frame.
    ///
    /// # Errors
    ///
    /// - As for [`FrameSet::add_frameset`].
    /// - As for [`set_current`](Plot3D::set_current), on the new current
    ///   Frame; the Frames are merged all the same.
    #[doc(alias = "astAddFrame")]
    // C: neither Plot3D nor Plot overrides AddFrame. The FrameSet branch of
    // frameset.c's AddFrame ends with astSetCurrent through the vtab, which
    // is Plot3D's SetCurrent and so runs UpdatePlots.
    pub fn add_frameset(
        &mut self,
        anchor: FrameRef,
        map: DynMapping,
        other: FrameSet,
    ) -> AstResult<()> {
        self.plot.add_frameset(anchor, map, other)?;
        self.update_plots()
    }

    /// Remap a Frame, as [`FrameSet::remap_frame`] does.
    ///
    /// Before the remapping, the Frame is made current and then the current
    /// Frame is made current again, each through
    /// [`set_current`](Plot3D::set_current), as the C library does it: the
    /// inner Plots are brought up to date with the Mapping not yet remapped,
    /// and are not brought up to date after it.
    ///
    /// # Errors
    ///
    /// - As for [`FrameSet::remap_frame`].
    /// - As for [`set_current`](Plot3D::set_current), on the Frame or on the
    ///   current Frame; the Frame is not remapped, and is left current if
    ///   making it current is what failed.
    #[doc(alias = "astRemapFrame")]
    // C: neither Plot3D nor Plot overrides RemapFrame. The FrameSet's
    // (frameset.c:8554) calls astSetCurrent( this, iframe ) and
    // astSetCurrent( this, icur ) through the vtab, which is Plot3D's
    // SetCurrent and so runs UpdatePlots, before it remaps.
    pub fn remap_frame(&mut self, which: FrameRef, map: DynMapping) -> AstResult<()> {
        self.with_plot_integrity(|fs| fs.remap_frame(which, map))
    }

    /// Remove a Frame, as [`FrameSet::remove_frame`] does.
    ///
    /// The pixel Frame ([`pix_frame`](Plot3D::pix_frame)), which defines the
    /// Mapping onto the graphics box, cannot be removed; removing a Frame
    /// before it keeps it on the same Frame. When the Current attribute is
    /// set and the Frame removed is the current Frame or one before it, the
    /// inner Plots are brought up to date with the current Frame afterwards,
    /// as [`set_current`](Plot3D::set_current) does, but before the pixel
    /// Frame's index moves, as the C library does it: the Plots then split
    /// the Plot3D as if the pixel Frame were the Frame after it.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Pxfrrm` when the Frame is the pixel Frame.
    /// - As for [`FrameSet::remove_frame`].
    /// - As for [`set_current`](Plot3D::set_current), on the new current
    ///   Frame; the Frame is removed all the same, and the pixel Frame's
    ///   index is not moved.
    #[doc(alias = "astRemoveFrame")]
    // C: RemoveFrame (plot3d.c:5450), then Plot's RemoveFrame (plot.c
    // 24665), then the FrameSet's (frameset.c:8741), which reselects the
    // current Frame with astSetCurrent or astClearCurrent through the vtab,
    // so Plot3D's UpdatePlots runs inside it, before plot3d.c decrements
    // pix_frame (c-library-quirks.md).
    pub fn remove_frame(&mut self, which: FrameRef) -> AstResult<()> {
        let fs = self.plot.frameset();
        let ifrm = match which {
            FrameRef::Index(i) => i,
            FrameRef::Base => fs.base_index(),
            FrameRef::Current => fs.current_index(),
            // Not a single Frame: the FrameSet reports it.
            FrameRef::AllFrames => return self.plot.remove_frame(which),
        };
        if ifrm == self.pix_frame {
            // C prints the index as given, AST__BASE and AST__CURRENT as
            // their values.
            let given: i64 = match which {
                FrameRef::Index(i) => i as i64,
                FrameRef::Base => 0,
                _ => -1,
            };
            return Err(AstError::new(
                ErrorCode::Pxfrrm,
                format!(
                    "astRemoveFrame(Plot3D): Cannot delete Frame number {given} from the \
                     supplied Plot3D since it is the Frame that defines the mapping onto the \
                     graphics plane."
                ),
            ));
        }
        let reselects = fs.test_current() && ifrm <= fs.current_index();
        self.plot.remove_frame(which)?;
        if reselects {
            self.update_plots()?;
        }
        if ifrm < self.pix_frame {
            self.pix_frame -= 1;
        }
        Ok(())
    }

    /// Make a change `f` to the FrameSet of the Plot part, then carry out
    /// the remappings of the current Frame it asks for (which keep the
    /// FrameSet's integrity when a Frame attribute changes, or keep
    /// coordinates with their axes when the axes are permuted), bringing the
    /// inner Plots up to date before each remapping as the C library does.
    ///
    /// Each remapping first makes its Frame current and then makes the
    /// current Frame current again, each through
    /// [`set_current`](Plot3D::set_current), so the inner Plots see the
    /// changed Frame with the Mapping not yet remapped; then the Frame's
    /// variant Mappings go, and it is remapped. An error stops the rest, as
    /// the C library's error status does.
    // C: RemapFrame (frameset.c:8552): astSetCurrent( this, iframe ),
    // astClearVariant, astSetCurrent( this, icur ), then the remap; the two
    // astSetCurrent calls reach plot3d.c SetCurrent and so UpdatePlots. It is
    // reached from PermAxes (frameset.c:8196) and from RestoreIntegrity
    // (frameset.c:9499) after a Frame attribute is set.
    pub(crate) fn with_plot_integrity<T>(
        &mut self,
        f: impl FnOnce(&mut FrameSet) -> AstResult<T>,
    ) -> AstResult<T> {
        let guard = DeferredRemaps::start(self.plot.frameset_mut());
        let result = f(&mut *guard.0);
        let pending = guard.0.take_deferred_remaps();
        drop(guard);
        let value = result?;
        for (idx, map) in pending {
            let icur = self.plot.frameset().current_index();
            self.set_current(FrameRef::Index(idx + 1))?;
            self.plot.frameset_mut().drop_remapped_variants(idx);
            self.set_current(FrameRef::Index(icur))?;
            self.plot.frameset_mut().remap_node(idx, map)?;
        }
        Ok(value)
    }

    /// Set or clear a Frame attribute with `f`, as
    /// [`with_plot_integrity`](Plot3D::with_plot_integrity) does, and then
    /// bring the inner Plots up to date with the result.
    // C: an attribute set through the attribute strings reaches plot3d.c
    // VSet, which runs UpdatePlots after the parent VSet (plot3d.c:7230).
    pub(crate) fn with_plot_attribute<T>(
        &mut self,
        f: impl FnOnce(&mut FrameSet) -> AstResult<T>,
    ) -> AstResult<T> {
        let value = self.with_plot_integrity(f)?;
        self.update_plots()?;
        Ok(value)
    }

    /// This Plot3D with `frameset` in place of its Plot part's.
    fn with_frameset(&self, frameset: FrameSet) -> Plot3D {
        Plot3D {
            plot: self.plot.with_frameset(frameset),
            ..self.clone()
        }
    }
}

// The FrameSet part as the attribute strings reach it. Selecting or clearing
// the current Frame, and remapping it to keep the FrameSet's integrity, go
// through the Plot3D's own methods, which bring the inner Plots up to date as
// C's SetCurrent and ClearCurrent do (frameset.c reaches both through the
// virtual function table, RemapFrame twice before it remaps).
#[cfg(feature = "attribute-strings")]
impl crate::attributes::frameset::FrameSetClass for Plot3D {
    fn fs(&self) -> &FrameSet {
        self.plot.frameset()
    }
    fn fs_mut(&mut self) -> &mut FrameSet {
        self.plot.frameset_mut()
    }
    fn select_current(&mut self, which: FrameRef) -> AstResult<()> {
        self.set_current(which)
    }
    fn unselect_current(&mut self) -> AstResult<()> {
        self.clear_current()
    }
    fn remap_current(&mut self, map: DynMapping) -> AstResult<()> {
        self.with_plot_integrity(|fs| fs.remap_frame(FrameRef::Current, map))
    }
}

// The Frame and Mapping methods that differ from a FrameSet's. The rest are
// generated into forward.rs.
impl Plot3D {
    // C: Equal (plot3d.c:2836): Plot's, then the inner Plots and Norm.
    fn equal_plot3d(&self, other: &Plot3D) -> bool {
        Frame::equal(&self.plot, &other.plot)
            && Frame::equal(&self.plot_xz, &other.plot_xz)
            && Frame::equal(&self.plot_yz, &other.plot_yz)
            && Frame::equal(&self.plot_xy, &other.plot_xy)
            && self.norm == other.norm
    }

    pub(crate) fn frame_equal(&self, other: &dyn Frame) -> bool {
        other
            .as_any()
            .downcast_ref::<Plot3D>()
            .is_some_and(|o| self.equal_plot3d(o))
    }

    pub(crate) fn mapping_equal(&self, other: &dyn Mapping) -> bool {
        other
            .as_any()
            .downcast_ref::<Plot3D>()
            .is_some_and(|o| self.equal_plot3d(o))
    }

    /// A FrameSet result from the inner FrameSet as a Plot3D, as C's
    /// FrameSet methods, which copy `this`, give a Plot3D.
    fn rewrap_frame(&self, frame: DynFrame) -> DynFrame {
        match frame.as_any().downcast_ref::<FrameSet>() {
            Some(fs) => Box::new(self.with_frameset(fs.clone())),
            None => frame,
        }
    }

    fn rewrap_mapping(&self, map: DynMapping) -> DynMapping {
        match map.as_any().downcast_ref::<FrameSet>() {
            Some(fs) => Box::new(self.with_frameset(fs.clone())),
            None => map,
        }
    }

    // C: Cast (plot3d.c:1790): a Plot3D is copied into a Plot3D, gives its
    // XY Plot as a Plot, and is cast into any other class as Plot casts its
    // Plot part.
    pub(crate) fn plot3d_cast(&self, other: &dyn Frame) -> AstResult<Option<DynFrame>> {
        if other.as_any().is::<Plot3D>() {
            return Ok(Some(Box::new(self.clone())));
        }
        if other.as_any().is::<Plot>() {
            return Ok(Some(Box::new(self.plot_xy.clone())));
        }
        if other.as_frameset().is_some() {
            return Ok(Some(Box::new(self.plot.frameset().clone())));
        }
        Frame::cast(self.plot.frameset(), other)
    }

    pub(crate) fn plot3d_snapshot(&self) -> DynFrame {
        Box::new(self.clone())
    }

    pub(crate) fn plot3d_frame_without_regions(&self) -> Option<DynFrame> {
        Frame::frame_without_regions(self.plot.frameset()).map(|f| self.rewrap_frame(f))
    }

    pub(crate) fn plot3d_simplify_frame(&self) -> AstResult<Option<DynFrame>> {
        Ok(Frame::simplify_frame(self.plot.frameset())?.map(|f| self.rewrap_frame(f)))
    }

    pub(crate) fn plot3d_simplified(&self, gate: ViaSimplify) -> AstResult<(DynMapping, bool)> {
        let (map, changed) = Mapping::simplified(self.plot.frameset(), gate)?;
        Ok((self.rewrap_mapping(map), changed))
    }

    pub(crate) fn plot3d_mapping_without_regions(&self) -> Option<DynMapping> {
        Mapping::mapping_without_regions(self.plot.frameset()).map(|m| self.rewrap_mapping(m))
    }
}

/// The 3-D graphics a Plot3D measures through when it works out a grid
/// without drawing, as when it is built, brings its inner Plots up to date
/// or gives a default that a grid chooses: it keeps the style attributes,
/// starting at 1, measures text as [`LogGrf3d`](crate::grf::LogGrf3d) does
/// at its default scale of 200 mm per world unit, and draws nothing.
// C: the 3-D graphics the C library has linked, grf3d_log.c for the
// probes the port is checked against, reached through the Plot3D's face
// callbacks while Ink is 0. Its astG3DAttr (grf3d_log.c:678) stores a value
// per attribute and primitive, astG3DQch (780) and astG3DTxExt (905)
// measure text through its text model at its default scale, and astG3DCap
// (718) reports no capabilities. A grid with Ink 0 draws nothing, so line,
// mark, text and flush are never called; they do nothing here. Each
// measurement gets fresh attribute values: grf_attrs sets and restores
// them, so the old values feed only the restore.
pub(crate) struct MeasuringGrf3d {
    attrs: Attr3d,
}

impl MeasuringGrf3d {
    pub(crate) fn new() -> Self {
        MeasuringGrf3d {
            attrs: Attr3d::new(),
        }
    }

    fn text_size(&self) -> f64 {
        self.attrs.get(GrfAttr::Size, GrfPrimitive::Text)
    }
}

impl Grf3d for MeasuringGrf3d {
    fn line(&mut self, _x: &[f32], _y: &[f32], _z: &[f32]) -> AstResult<()> {
        Ok(())
    }

    fn mark(
        &mut self,
        _x: &[f32],
        _y: &[f32],
        _z: &[f32],
        _marker: i32,
        _norm: [f32; 3],
    ) -> AstResult<()> {
        Ok(())
    }

    fn text(
        &mut self,
        _text: &str,
        _reference: [f32; 3],
        _just: Justification,
        _up: [f32; 3],
        _norm: [f32; 3],
    ) -> AstResult<()> {
        Ok(())
    }

    fn text_extent(
        &mut self,
        text: &str,
        reference: [f32; 3],
        just: Justification,
        up: [f32; 3],
        norm: [f32; 3],
    ) -> AstResult<TextBox3d> {
        text_extent(
            "astG3DTxExt",
            text,
            reference,
            just,
            up,
            norm,
            self.text_size(),
            DEFAULT_MM_PER_WORLD,
        )
    }

    fn char_height(&mut self) -> AstResult<f32> {
        Ok(char_height(self.text_size(), DEFAULT_MM_PER_WORLD))
    }

    fn attr(&mut self, attr: GrfAttr, value: Option<f64>, prim: GrfPrimitive) -> AstResult<f64> {
        Ok(self.attrs.set(attr, value, prim).0)
    }

    fn cap(&mut self, _cap: GrfCap, _value: i32) -> bool {
        false
    }

    fn flush(&mut self) -> AstResult<()> {
        Ok(())
    }
}

// Generated by tools/oracle_fixtures/plot3d_construct_probe.c.
#[cfg(test)]
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../tests/plot3d_construct_oracle/cases.rs"]
mod construct_oracle;

/// The state a Plot3D keeps that its public interface does not show,
/// checked against C's for the probe's constructions; the integration tests
/// in `tests/test_plot3d.rs` check the rest.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::CmpFrame;
    use crate::mappings::{MatrixMap, UnitMap};

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(name),
        )
        .unwrap()
    }

    fn read_ast(name: &str) -> DynFrame {
        crate::from_native_string(&fixture(name))
            .unwrap()
            .into_frame()
            .unwrap()
    }

    fn read_head(name: &str) -> FrameSet {
        use crate::channel::Channel;
        let mut fc = crate::fitschan::FitsChan::from_header(&fixture(name)).unwrap();
        match fc.read().unwrap().unwrap() {
            crate::AnyObject::FrameSet(fs) => fs,
            _ => panic!("{name} is not a FrameSet"),
        }
    }

    fn basic(naxes: usize, domain: &str) -> crate::frames::BasicFrame {
        let mut f = BasicFrameBuilder::new(naxes).build().unwrap();
        if !domain.is_empty() {
            f.set_domain(domain);
        }
        f
    }

    /// The Frame a case id names, as the probe builds it.
    fn frame(id: &str) -> DynFrame {
        match id {
            "frame3" => Box::new(basic(3, "CUBE")),
            "frame4" => Box::new(basic(4, "HYPER")),
            "frame2" => Box::new(basic(2, "")),
            "test1" => read_ast("programs/testplot3d/plot3d-test1.ast"),
            "cube" => Box::new(read_head("wcsconv/inputs/skyspec3d.head")),
            "cube_perm" => {
                let mut fs = read_head("wcsconv/inputs/skyspec3d.head");
                let ci = fs.current_index();
                fs.set_current(FrameRef::Index(fs.base_index())).unwrap();
                fs.perm_axes(&[3, 1, 2]).unwrap();
                fs.set_current(FrameRef::Index(ci)).unwrap();
                fs.perm_axes(&[3, 1, 2]).unwrap();
                Box::new(fs)
            }
            "skywrap" => {
                let sky_extra = CmpFrame::new(
                    Box::new(crate::frames::SkyFrame::unset_system()),
                    Box::new(basic(1, "EXTRA")),
                )
                .unwrap();
                let mut fs = FrameSet::new(Box::new(basic(3, "PIX")));
                fs.add_frame(
                    FrameRef::Base,
                    Box::new(UnitMap::new(3).unwrap()),
                    Box::new(sky_extra),
                )
                .unwrap();
                Box::new(fs)
            }
            "matrix" => {
                let m = MatrixMap::new(ndarray::array![
                    [1.0, 0.5, 0.25],
                    [0.5, 1.0, 0.5],
                    [0.25, 0.5, 1.0]
                ])
                .unwrap();
                let mut fs = FrameSet::new(Box::new(basic(3, "PIX")));
                fs.add_frame(FrameRef::Base, Box::new(m), Box::new(basic(3, "WORLD")))
                    .unwrap();
                Box::new(fs)
            }
            "plot3d_of_plot3d" => Box::new(
                Plot3D::new(
                    read_ast("programs/testplot3d/plot3d-test1.ast").as_ref(),
                    [-1.0, -1.0, -1.0, 1.0, 1.0, 1.0],
                    [0.5, 0.5, 0.5, 155.5, 107.5, 1640.5],
                )
                .unwrap(),
            ),
            "region" => read_ast("plot3d/inputs/box3d.ast"),
            _ => panic!("unknown frame id {id}"),
        }
    }

    /// The bookkeeping the probe records that is not public, and whether it
    /// differs from the C library's.
    fn bookkeeping_differences(p3d: &Plot3D, case: &construct_oracle::Construct) -> Option<String> {
        let got = format!(
            "{:?}",
            (
                p3d.base_plot,
                p3d.axis_plot,
                p3d.axis_index,
                p3d.root_corner.is_some(),
                p3d.plot.graphics_box(),
                p3d.plot.test_grf().then(|| p3d.plot.grf()),
                p3d.norm,
            )
        );
        let want = format!(
            "{:?}",
            (
                case.base_plot,
                case.axis_plot,
                case.axis_index,
                case.root_corner_set,
                case.part_bounds,
                case.part_grf,
                [None::<f64>; 3],
            )
        );
        (got != want).then(|| format!("got {got}, C gives {want}"))
    }

    /// Apply one of the probe's operations, as `tests/test_plot3d.rs` does.
    fn apply_op(p3d: &mut Plot3D, op: &str) -> AstResult<()> {
        use crate::frames::FrameSearch;
        if let Some(n) = op.strip_prefix("set_current:") {
            p3d.set_current(FrameRef::Index(n.parse().unwrap()))
        } else if op == "clear_current" {
            p3d.clear_current()
        } else if op == "add_galactic" {
            let sky = CmpFrame::new(
                Box::new(crate::frames::SkyFrame::new(
                    crate::frames::SkySystem::Galactic,
                )),
                Box::new(basic(1, "EXTRA")),
            )
            .unwrap();
            p3d.add_frame(
                FrameRef::Current,
                Box::new(UnitMap::new(3).unwrap()),
                Box::new(sky),
            )?;
            let nframe = p3d.plot.frameset().nframe();
            p3d.set_current(FrameRef::Index(nframe))
        } else if op == "add_perm" {
            let perm = crate::mappings::PermMap::new(&[2, 3, 1], &[3, 1, 2], &[]).unwrap();
            p3d.add_frame(
                FrameRef::Current,
                Box::new(perm),
                Box::new(basic(3, "PERM")),
            )
        } else if op == "add_frameset" {
            // A FrameSet of a 3-D Frame and a Galactic sky with a 1-D Frame,
            // merged through a UnitMap from the current Frame; its current
            // Frame, the sky, becomes current.
            let mut other = FrameSet::new(Box::new(basic(3, "MERGED")));
            let sky = CmpFrame::new(
                Box::new(crate::frames::SkyFrame::new(
                    crate::frames::SkySystem::Galactic,
                )),
                Box::new(basic(1, "EXTRA")),
            )
            .unwrap();
            other.add_frame(
                FrameRef::Base,
                Box::new(UnitMap::new(3).unwrap()),
                Box::new(sky),
            )?;
            p3d.add_frameset(FrameRef::Current, Box::new(UnitMap::new(3).unwrap()), other)
        } else if let Some(n) = op.strip_prefix("remap_zoom:") {
            // A Frame remapped by a ZoomMap of factor 2.
            let n: usize = n.parse().unwrap();
            let naxes = p3d.frameset().frame(FrameRef::Index(n))?.naxes();
            p3d.remap_frame(
                FrameRef::Index(n),
                Box::new(crate::mappings::ZoomMap::new(naxes, 2.0).unwrap()),
            )
        } else if let Some(perm) = op.strip_prefix("perm_axes:") {
            let perm: Vec<usize> = perm.split(',').map(|a| a.parse().unwrap()).collect();
            Frame::perm_axes(p3d, &perm)
        } else if let Some(rest) = op.strip_prefix("set_unit:") {
            // A Frame attribute set, which keeps the FrameSet's integrity by
            // remapping the current Frame.
            let (axis, unit) = rest.split_once(':').unwrap();
            Frame::set_unit(p3d, axis.parse().unwrap(), unit)
        } else if let Some(rest) = op.strip_prefix("set_label:") {
            let (axis, label) = rest.split_once(':').unwrap();
            Frame::set_label(p3d, axis.parse().unwrap(), label)
        } else if let Some(axis) = op.strip_prefix("clear_label:") {
            Frame::clear_label(p3d, axis.parse().unwrap())
        } else if let Some(title) = op.strip_prefix("set_title:") {
            Frame::set_title(p3d, title)
        } else if let Some(n) = op.strip_prefix("set_digits:") {
            Frame::set_digits(p3d, n.parse().unwrap())
        } else if let Some(mjd) = op.strip_prefix("set_epoch_mjd:") {
            Frame::set_epoch_mjd(p3d, mjd.parse().unwrap())
        } else if op == "remove_frame:current" {
            p3d.remove_frame(FrameRef::Current)
        } else if let Some(n) = op.strip_prefix("remove_frame:") {
            p3d.remove_frame(FrameRef::Index(n.parse().unwrap()))
        } else if let Some(domain) = op.strip_prefix("find_frame:") {
            p3d.find_frame_template(&basic(3, domain), domain)?.unwrap();
            Ok(())
        } else {
            panic!("unknown operation {op}")
        }
    }

    #[test]
    fn plot3d_change_bookkeeping_matches_the_c_library() {
        let mut failures = Vec::new();
        for (n, case) in construct_oracle::CHANGE_CASES.iter().enumerate() {
            let start = construct_oracle::CONSTRUCT_CASES
                .iter()
                .find(|c| c.id == case.id)
                .unwrap();
            let mut p3d =
                Plot3D::new(frame(start.id).as_ref(), start.graphbox, start.basebox).unwrap();
            case.op
                .split(';')
                .try_for_each(|op| apply_op(&mut p3d, op))
                .unwrap();
            if let Some(d) = bookkeeping_differences(&p3d, &case.state) {
                failures.push(format!("change {n} ({} {}): {d}", case.id, case.op));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn plot3d_bookkeeping_matches_the_c_library() {
        let mut failures = Vec::new();
        for (n, case) in construct_oracle::CONSTRUCT_CASES.iter().enumerate() {
            let p3d = if case.id == "null" {
                Plot3D::default_frame(case.graphbox, case.basebox)
            } else {
                Plot3D::new(frame(case.id).as_ref(), case.graphbox, case.basebox)
            }
            .unwrap();
            if let Some(d) = bookkeeping_differences(&p3d, case) {
                failures.push(format!("case {n} ({}): {d}", case.id));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
    #[test]
    fn root_corner_letters_round_trip() {
        for bits in 0..8 {
            let corner = RootCorner::from_bits(bits).unwrap();
            assert_eq!(corner.bits(), bits);
            let parsed: RootCorner = corner.letters().to_lowercase().parse().unwrap();
            assert_eq!(parsed, corner);
        }
        assert_eq!(RootCorner::from_bits(8), None);
        assert_eq!(
            "LLX".parse::<RootCorner>().unwrap_err().code(),
            ErrorCode::Attin
        );
    }
}
