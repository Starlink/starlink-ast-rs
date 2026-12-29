// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A Plot3D's attributes: its own, `RootCorner` and `Norm`, and those of a
//! Plot, which it keeps in its Plot part and passes on to its inner Plots.
// C: plot3d.c. The Plot attributes are the MAKE_GET, MAKE_SET and MAKE_CLEAR
// functions of the per-axis MAKE_ALL table (plot3d.c:7417), the MAKE_SET1
// and MAKE_CLEAR1 functions of the table of the others (plot3d.c:7444) and
// the MAKE_SET2 and MAKE_CLEAR2 functions of the element styles
// (plot3d.c:7466), which go through Element2D (plot3d.c:2679). Each sets or
// clears the Plot part with the parent Plot's method, which checks the axis
// against the Plot part's three inputs and names the Plot3D in its message,
// and then the inner Plots; a getter gives the Plot part's value, except that
// a per-axis attribute the Plot part does not have reads as the labelling
// Plot's (AxisPlot, plot3d.c:1538). Plot3D does not override the testers.
// The attributes in none of the tables (Edge, LabelAt, Centre, DrawTitle,
// TitleGap, TextGapType and Grf) are the Plot part's alone. Plot's Ink is
// protected in C and a drawing argument in the port, so it has no accessor.
//
// Each setting or clearing reaches plot3d.c VSet or Clear through the
// attribute strings, which bring the inner Plots up to date with
// UpdatePlots once it has succeeded; every setter and clearer here does the
// same, and so returns the errors that can give.

use super::{Plane, Plot3D, RootCorner};
use crate::constants::BAD_VALUE;
use crate::error::{AstError, AstResult, ErrorCode};
use crate::mappings::Mapping;
use crate::plot::elements::{NPID, grf_item};
use crate::plot::{Clip, Edge, Labelling, Plot, PlotElement, TextGapType};

const PLANES: [Plane; 3] = [Plane::Xy, Plane::Xz, Plane::Yz];

/// The inner Plots a per-axis Plot attribute goes to besides the Plot part.
// C: the whichplots argument of MAKE_SET and MAKE_CLEAR: 0 and 1. The
// macros also allow -1, for all three Plots, which no attribute uses.
#[derive(Clone, Copy)]
enum Which {
    /// The two Plots whose planes include the axis.
    Both,
    /// The Plot that labels the axis.
    Labelling,
}

/// A Plot setter's result, which is `()` for one that cannot fail.
trait Done {
    fn done(self) -> AstResult<()>;
}

impl Done for () {
    fn done(self) -> AstResult<()> {
        Ok(())
    }
}

impl Done for AstResult<()> {
    fn done(self) -> AstResult<()> {
        self
    }
}

/// A Plot3D whose setters and clearers leave its inner Plots as they are,
/// until this is dropped, which puts back the setting it had before, so that
/// a panic while a string is applied does not leave the updates held back.
#[cfg(feature = "attribute-strings")]
struct DeferredUpdate<'a> {
    p3d: &'a mut Plot3D,
    outer: bool,
}

#[cfg(feature = "attribute-strings")]
impl<'a> DeferredUpdate<'a> {
    fn start(p3d: &'a mut Plot3D) -> Self {
        let outer = std::mem::replace(&mut p3d.defer_update, true);
        DeferredUpdate { p3d, outer }
    }
}

#[cfg(feature = "attribute-strings")]
impl Drop for DeferredUpdate<'_> {
    fn drop(&mut self) {
        self.p3d.defer_update = self.outer;
    }
}

impl Plot3D {
    /// Make an attribute change `f`, then, if it succeeds, bring the inner
    /// Plots up to date. Unlike [`with_plot_attribute`](Plot3D::with_plot_attribute),
    /// which also remaps the current Frame to keep the FrameSet's integrity
    /// after a Frame attribute changes, it has no remapping step, since a
    /// Plot attribute touches no Frame.
    ///
    /// While a string of settings or of names to clear is being applied,
    /// the update is left to the end of the string.
    // C: plot3d.c VSet (plot3d.c:7230) and Clear (plot3d.c:2267).
    fn with_inner_plot_update<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> AstResult<T>,
    ) -> AstResult<T> {
        let value = f(self)?;
        if !self.defer_update {
            self.update_plots()?;
        }
        Ok(value)
    }

    /// Apply `f`, a string of settings or of names to clear, with each
    /// attribute change leaving the inner Plots as they are, and then, if
    /// it succeeds, bring them up to date once.
    // C: plot3d.c VSet and Clear: the parent's, then UpdatePlots, which does
    // nothing once the status is bad.
    #[cfg(feature = "attribute-strings")]
    pub(crate) fn with_one_update(
        &mut self,
        f: impl FnOnce(&mut Self) -> AstResult<()>,
    ) -> AstResult<()> {
        let result = {
            let guard = DeferredUpdate::start(self);
            f(&mut *guard.p3d)
        };
        result?;
        self.update_plots()
    }

    /// The 0-based index of a 1-based axis of a per-axis Plot attribute,
    /// checked as the Plot part checks it.
    fn plot_axis(&self, op: &str, name: &str, axis: usize) -> AstResult<usize> {
        self.plot.attr_axis_in("Plot3D", op, name, axis)
    }

    /// The inner Plots, and their 1-based axes, that a per-axis attribute of
    /// 0-based world axis `axis3d` goes to.
    fn axis_targets(&self, which: Which, axis3d: usize) -> AstResult<Vec<(Plane, usize)>> {
        Ok(match which {
            Which::Both => match axis3d {
                0 => vec![(Plane::Xy, 1), (Plane::Xz, 1)],
                1 => vec![(Plane::Xy, 2), (Plane::Yz, 1)],
                _ => vec![(Plane::Xz, 2), (Plane::Yz, 2)],
            },
            Which::Labelling => vec![self.axis_plot(axis3d)?],
        })
    }

    /// The inner Plots, and the element of each, that a style of single
    /// element `element` goes to: the element itself in all three for one
    /// that belongs to no axis, else the element of the right 2-D axis in
    /// each of the two Plots that show the world axis.
    // C: Element2D (plot3d.c:2679).
    fn element_targets(&self, element: PlotElement) -> AstResult<Vec<(Plane, PlotElement)>> {
        let id = element as usize;
        let Some(axis3d) = grf_item(id).1 else {
            return Ok(PLANES.iter().map(|&p| (p, element)).collect());
        };
        // The element of the same kind for 2-D axis 1, and for axis 2.
        let id1 = id - axis3d;
        let mut out = Vec::with_capacity(2);
        for k in 0..2 {
            let code = self.axis_plot[k][axis3d];
            // The message is the port's own: C's GET_PLOT gives NULL for a
            // code that names no Plot, and reports nothing of its own.
            let plane = Plane::from_code(code).ok_or_else(|| {
                AstError::new(
                    ErrorCode::Inter,
                    format!(
                        "Element2D(Plot3D): Illegal value {code} for the Plot of axis {} \
                         (internal AST programming error).",
                        axis3d + 1
                    ),
                )
            })?;
            let e = if self.axis_index[k][axis3d] != 0 {
                id1 + 1
            } else {
                id1
            };
            out.push((plane, PlotElement::ALL[e]));
        }
        Ok(out)
    }

    /// The LogPlot value C's getter gives, as the integer stored.
    fn log_plot_value(&self, axis: usize) -> AstResult<i32> {
        let i = self.plot_axis("Test", "LogPlot", axis)?;
        if let Some(v) = self.plot.attrs.log_plot[i] {
            return Ok(v);
        }
        let (plane, axis2d) = self.axis_plot(i)?;
        Ok(self.plane(plane).attrs.log_plot[axis2d - 1].unwrap_or(0))
    }

    /// Set or clear a per-axis attribute with `f` on the Plot part and on
    /// the inner Plots `which` names, without bringing the inner Plots up
    /// to date: C's MAKE_SET or MAKE_CLEAR function itself.
    fn forward_axis(
        &mut self,
        op: &str,
        name: &str,
        which: Which,
        axis: usize,
        f: impl Fn(&mut Plot, usize) -> AstResult<()>,
    ) -> AstResult<()> {
        self.plot_axis(op, name, axis)?;
        f(&mut self.plot, axis)?;
        for (plane, axis2d) in self.axis_targets(which, axis - 1)? {
            f(self.plane_mut(plane), axis2d)?;
        }
        Ok(())
    }

    /// Set or clear an attribute that is not per-axis or per-element with
    /// `f` on the Plot part and, if `forward`, on each inner Plot, without
    /// bringing the inner Plots up to date.
    fn forward_scalar(
        &mut self,
        forward: bool,
        f: impl Fn(&mut Plot) -> AstResult<()>,
    ) -> AstResult<()> {
        f(&mut self.plot)?;
        if forward {
            for plane in PLANES {
                f(self.plane_mut(plane))?;
            }
        }
        Ok(())
    }

    /// Set or clear an element style with `f` for an element, or for each
    /// member of a group, on the Plot part and on the inner Plots each
    /// single element goes to, without bringing the inner Plots up to date.
    fn forward_style(
        &mut self,
        element: PlotElement,
        f: impl Fn(&mut Plot, PlotElement) -> AstResult<()>,
    ) -> AstResult<()> {
        for id in element.members(Mapping::nin(&self.plot)) {
            let single = PlotElement::ALL[id];
            f(&mut self.plot, single)?;
            for (plane, e) in self.element_targets(single)? {
                f(self.plane_mut(plane), e)?;
            }
        }
        Ok(())
    }

    /// Set LogPlot as [`set_log_plot`](Plot3D::set_log_plot) does, without
    /// bringing the inner Plots up to date.
    fn forward_log_plot(&mut self, axis: usize, value: bool) -> AstResult<()> {
        let i = Plot::log_plot_axis_in("Plot3D", "Set", axis)?;
        let oldval = self.log_plot_value(axis)?;
        if value != (oldval != 0) {
            if self.plot.toggle_log_lin(axis, oldval != 0)? {
                self.plot.attrs.log_plot[i] = Some(i32::from(oldval == 0));
            }
        } else {
            self.plot.attrs.log_plot[i] = Some(oldval);
        }
        for (plane, axis2d) in self.axis_targets(Which::Both, i)? {
            self.plane_mut(plane).set_log_plot(axis2d, value)?;
        }
        Ok(())
    }

    /// Set again, on the Plot part and the inner Plots it forwards to, each
    /// Plot attribute the Plot part has set, as a Plot3D read from a dump
    /// does once its inner Plots are read, so that they hold the Plot3D's
    /// values. The inner Plots are not brought up to date afterwards.
    // C: the two COPY_ATTR lists at the end of astLoadPlot3D_, in their
    // order. C also copies Ink, which a dump does not hold.
    pub(super) fn copy_plot_attrs(&mut self) -> AstResult<()> {
        self.copy_axis_attrs_before_log_plot()?;
        for axis in 1..=3 {
            if self.test_log_plot(axis)? {
                let value = self.log_plot(axis)?;
                self.forward_log_plot(axis, value)?;
            }
        }
        self.copy_axis_attrs_after_log_plot()?;
        self.copy_style_attrs()?;
        self.copy_scalar_attrs()
    }
}

/// The accessors of a per-axis Plot attribute that goes to the Plot part
/// and to the inner Plots `$which` names. The getter of the Plot part's
/// value, else the labelling Plot's, checks the axis as the tester does.
macro_rules! forwarded_axis_attr {
    ($get:ident, $set:ident, $test:ident, $clear:ident, $ty:ty, $name:literal, $which:ident) => {
        #[doc = concat!("[`Plot::", stringify!($get), "`] for world axis 1, 2 or 3: its ")]
        #[doc = "value if set on the Plot3D, else the value of the inner Plot that labels the axis."]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- `ErrorCode::Axiin` when `axis` is not 1, 2 or 3."]
        // C: MAKE_GET, which tests the attribute first.
        pub fn $get(&self, axis: usize) -> AstResult<$ty> {
            if self.$test(axis)? {
                return self.plot.$get(axis);
            }
            let (plane, axis2d) = self.axis_plot(axis - 1)?;
            self.plane(plane).$get(axis2d)
        }

        #[doc = concat!("Set [`", stringify!($get), "`](Plot3D::", stringify!($get), ") on the Plot3D and on ", which_doc!($which), ".")]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- `ErrorCode::Axiin` when `axis` is not 1, 2 or 3."]
        #[doc = "- Any error from bringing the inner Plots up to date."]
        pub fn $set(&mut self, axis: usize, value: $ty) -> AstResult<()> {
            self.with_inner_plot_update(|p| {
                p.forward_axis("Set", $name, Which::$which, axis, |pl, a| pl.$set(a, value))
            })
        }

        #[doc = concat!("Whether [`", stringify!($get), "`](Plot3D::", stringify!($get), ") is set on the Plot3D.")]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- `ErrorCode::Axiin` when `axis` is not 1, 2 or 3."]
        pub fn $test(&self, axis: usize) -> AstResult<bool> {
            self.plot_axis("Test", $name, axis)?;
            self.plot.$test(axis)
        }

        #[doc = concat!("Clear [`", stringify!($get), "`](Plot3D::", stringify!($get), ") on the Plot3D and on ", which_doc!($which), ".")]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- `ErrorCode::Axiin` when `axis` is not 1, 2 or 3."]
        #[doc = "- Any error from bringing the inner Plots up to date."]
        pub fn $clear(&mut self, axis: usize) -> AstResult<()> {
            self.with_inner_plot_update(|p| {
                p.forward_axis("Clear", $name, Which::$which, axis, |pl, a| pl.$clear(a))
            })
        }
    };
}

/// The forwarded per-axis Plot attributes of `forwarded_axis_attr`, with a
/// function `$copy` that sets each again for each axis the Plot part has it
/// set on, as a Plot3D read from a dump does.
macro_rules! forwarded_axis_attrs {
    ($copy:ident; $(($get:ident, $set:ident, $test:ident, $clear:ident, $ty:ty, $name:literal, $which:ident)),* $(,)?) => {
        impl Plot3D {
            $(forwarded_axis_attr!($get, $set, $test, $clear, $ty, $name, $which);)*

            fn $copy(&mut self) -> AstResult<()> {
                $(
                    for axis in 1..=3 {
                        if self.$test(axis)? {
                            let value = self.$get(axis)?;
                            self.forward_axis("Set", $name, Which::$which, axis, |pl, a| {
                                pl.$set(a, value)
                            })?;
                        }
                    }
                )*
                Ok(())
            }
        }
    };
}

/// The inner Plots a `Which` names, for the docs.
macro_rules! which_doc {
    (Both) => {
        "the two inner Plots that show the axis"
    };
    (Labelling) => {
        "the inner Plot that labels the axis"
    };
}

/// The accessors of a per-axis Plot attribute that is the Plot part's
/// alone.
macro_rules! own_axis_attr {
    ($get:ident, $set:ident, $test:ident, $clear:ident, $ty:ty, $name:literal) => {
        #[doc = concat!("[`Plot::", stringify!($get), "`] for world axis 1, 2 or 3, which the ")]
        #[doc = "Plot3D keeps to itself: its inner Plots have their own."]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- `ErrorCode::Axiin` when `axis` is not 1, 2 or 3."]
        pub fn $get(&self, axis: usize) -> AstResult<$ty> {
            self.plot_axis("Get", $name, axis)?;
            self.plot.$get(axis)
        }

        #[doc = concat!("Set [`", stringify!($get), "`](Plot3D::", stringify!($get), ").")]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- `ErrorCode::Axiin` when `axis` is not 1, 2 or 3."]
        #[doc = "- Any error from bringing the inner Plots up to date."]
        pub fn $set(&mut self, axis: usize, value: $ty) -> AstResult<()> {
            self.with_inner_plot_update(|p| {
                p.plot_axis("Set", $name, axis)?;
                p.plot.$set(axis, value)
            })
        }

        #[doc = concat!("Whether [`", stringify!($get), "`](Plot3D::", stringify!($get), ") is set.")]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- `ErrorCode::Axiin` when `axis` is not 1, 2 or 3."]
        pub fn $test(&self, axis: usize) -> AstResult<bool> {
            self.plot_axis("Test", $name, axis)?;
            self.plot.$test(axis)
        }

        #[doc = concat!("Clear [`", stringify!($get), "`](Plot3D::", stringify!($get), ").")]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- `ErrorCode::Axiin` when `axis` is not 1, 2 or 3."]
        #[doc = "- Any error from bringing the inner Plots up to date."]
        pub fn $clear(&mut self, axis: usize) -> AstResult<()> {
            self.with_inner_plot_update(|p| {
                p.plot_axis("Clear", $name, axis)?;
                p.plot.$clear(axis)
            })
        }
    };
}

/// The accessors of a Plot attribute that is not per-axis or per-element:
/// set and cleared on the Plot part and, when `$forward` is true, on each
/// inner Plot.
macro_rules! scalar_attr {
    ($get:ident, $set:ident, $test:ident, $clear:ident, $ty:ty, $forward:literal, $doc:literal) => {
        #[doc = concat!("[`Plot::", stringify!($get), "`], ", $doc)]
        pub fn $get(&self) -> $ty {
            self.plot.$get()
        }

        #[doc = concat!("Set [`", stringify!($get), "`](Plot3D::", stringify!($get), ").")]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = concat!("- As for [`Plot::", stringify!($set), "`].")]
        #[doc = "- Any error from bringing the inner Plots up to date."]
        pub fn $set(&mut self, value: $ty) -> AstResult<()> {
            self.with_inner_plot_update(|p| p.forward_scalar($forward, |pl| pl.$set(value).done()))
        }

        #[doc = concat!("Whether [`", stringify!($get), "`](Plot3D::", stringify!($get), ") is set on the Plot3D.")]
        pub fn $test(&self) -> bool {
            self.plot.$test()
        }

        #[doc = concat!("Clear [`", stringify!($get), "`](Plot3D::", stringify!($get), ").")]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- Any error from bringing the inner Plots up to date."]
        pub fn $clear(&mut self) -> AstResult<()> {
            self.with_inner_plot_update(|p| {
                p.forward_scalar($forward, |pl| {
                    pl.$clear();
                    Ok(())
                })
            })
        }
    };
}

/// The Plot attributes of `scalar_attr` that a Plot3D forwards to its inner
/// Plots, with a function `$copy` that sets each again if the Plot part has
/// it set, as a Plot3D read from a dump does.
macro_rules! forwarded_scalar_attrs {
    ($copy:ident; $(($get:ident, $set:ident, $test:ident, $clear:ident, $ty:ty)),* $(,)?) => {
        impl Plot3D {
            $(scalar_attr!($get, $set, $test, $clear, $ty, true, "set and cleared on the Plot3D and on each of its inner Plots.");)*

            fn $copy(&mut self) -> AstResult<()> {
                $(
                    if self.$test() {
                        let value = self.$get();
                        self.forward_scalar(true, |pl| pl.$set(value).done())?;
                    }
                )*
                Ok(())
            }
        }
    };
}

/// The accessors of an element style: set and cleared on the Plot part
/// and, for each single element (each member of a group), on the inner
/// Plots its axis gives.
macro_rules! style_attr {
    ($get:ident, $set:ident, $test:ident, $clear:ident, $ty:ty) => {
        #[doc = concat!("[`Plot::", stringify!($get), "`] of an element of the Plot3D, whose ")]
        #[doc = "elements of axis 3 are those of world axis 3."]
        pub fn $get(&self, element: PlotElement) -> $ty {
            self.plot.$get(element)
        }

        #[doc = concat!("Set [`", stringify!($get), "`](Plot3D::", stringify!($get), ") for an element, or for each member of a group, ")]
        #[doc = "on the Plot3D and on its inner Plots: an element of a world axis goes to the "]
        #[doc = "element of that axis in each of the two inner Plots that show it, any other "]
        #[doc = "element to the same element of all three."]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = concat!("- As for [`Plot::", stringify!($set), "`].")]
        #[doc = "- Any error from bringing the inner Plots up to date."]
        pub fn $set(&mut self, element: PlotElement, value: $ty) -> AstResult<()> {
            self.with_inner_plot_update(|p| {
                p.forward_style(element, |pl, e| pl.$set(e, value).done())
            })
        }

        #[doc = concat!("Whether [`", stringify!($get), "`](Plot3D::", stringify!($get), ") is set on the Plot3D for an element, or for every member of a group.")]
        pub fn $test(&self, element: PlotElement) -> bool {
            self.plot.$test(element)
        }

        #[doc = concat!("Clear [`", stringify!($get), "`](Plot3D::", stringify!($get), ") for an element, or for each member of a group, ")]
        #[doc = "on the Plot3D and on the inner Plots its setter reaches."]
        #[doc = ""]
        #[doc = "# Errors"]
        #[doc = ""]
        #[doc = "- Any error from bringing the inner Plots up to date."]
        pub fn $clear(&mut self, element: PlotElement) -> AstResult<()> {
            self.with_inner_plot_update(|p| {
                p.forward_style(element, |pl, e| {
                    pl.$clear(e);
                    Ok(())
                })
            })
        }
    };
}

/// The element styles of `style_attr`, with a function `$copy` that sets
/// each again for each single element the Plot part has it set for, as a
/// Plot3D read from a dump does.
macro_rules! style_attrs {
    ($copy:ident; $(($get:ident, $set:ident, $test:ident, $clear:ident, $ty:ty)),* $(,)?) => {
        impl Plot3D {
            $(style_attr!($get, $set, $test, $clear, $ty);)*

            fn $copy(&mut self) -> AstResult<()> {
                $(
                    for &element in &PlotElement::ALL[..NPID] {
                        if self.plot.$test(element) {
                            let value = self.plot.$get(element);
                            self.forward_style(element, |pl, e| pl.$set(e, value).done())?;
                        }
                    }
                )*
                Ok(())
            }
        }
    };
}

// The per-axis Plot attributes C forwards, each with C's whichplots: 0 is
// Both, 1 is Labelling (plot3d.c:7422), in two lists either side of LogPlot,
// whose setter and clearer are written out below, so that a Plot3D read
// from a dump sets them again in C's order.
forwarded_axis_attrs! {
    copy_axis_attrs_before_log_plot;
    (min_tick, set_min_tick, test_min_tick, clear_min_tick, i32, "MinTick", Both),
    (abbreviate, set_abbreviate, test_abbreviate, clear_abbreviate, bool, "Abbrev", Labelling),
    (tick_gap, set_tick_gap, test_tick_gap, clear_tick_gap, f64, "Gap", Labelling),
    (log_gap, set_log_gap, test_log_gap, clear_log_gap, f64, "LogGap", Labelling),
}
forwarded_axis_attrs! {
    copy_axis_attrs_after_log_plot;
    (log_ticks, set_log_ticks, test_log_ticks, clear_log_ticks, bool, "LogTicks", Both),
    (log_label, set_log_label, test_log_label, clear_log_label, bool, "LogLabel", Labelling),
    (label_up, set_label_up, test_label_up, clear_label_up, bool, "LabelUp", Labelling),
    (draw_axes, set_draw_axes, test_draw_axes, clear_draw_axes, bool, "DrawAxes", Both),
    (label_units, set_label_units, test_label_units, clear_label_units, bool, "LabelUnits", Labelling),
    (min_tick_len, set_min_tick_len, test_min_tick_len, clear_min_tick_len, f64, "MinTickLen", Both),
    (maj_tick_len, set_maj_tick_len, test_maj_tick_len, clear_maj_tick_len, f64, "MajTickLen", Both),
    (num_lab, set_num_lab, test_num_lab, clear_num_lab, bool, "NumLab", Labelling),
    (num_lab_gap, set_num_lab_gap, test_num_lab_gap, clear_num_lab_gap, f64, "NumLabGap", Labelling),
    (text_lab, set_text_lab, test_text_lab, clear_text_lab, bool, "TextLab", Labelling),
    (text_lab_gap, set_text_lab_gap, test_text_lab_gap, clear_text_lab_gap, f64, "TextLabGap", Labelling),
}

// The per-axis Plot attributes C does not forward.
#[rustfmt::skip]
impl Plot3D {
    own_axis_attr!(edge, set_edge, test_edge, clear_edge, Edge, "Edge");
    own_axis_attr!(label_at, set_label_at, test_label_at, clear_label_at, f64, "LabelAt");
    own_axis_attr!(tick_centre, set_tick_centre, test_tick_centre, clear_tick_centre, f64, "Centre");
}

// The Plot attributes that are not per-axis or per-element: the ten C
// forwards to all three Plots (plot3d.c:7448), in its order, and the rest,
// which it does not.
forwarded_scalar_attrs! {
    copy_scalar_attrs;
    (tol, set_tol, test_tol, clear_tol, f64),
    (invisible, set_invisible, test_invisible, clear_invisible, bool),
    (tick_all, set_tick_all, test_tick_all, clear_tick_all, bool),
    (force_exterior, set_force_exterior, test_force_exterior, clear_force_exterior, bool),
    (border, set_border, test_border, clear_border, bool),
    (clip, set_clip, test_clip, clear_clip, Clip),
    (clip_op, set_clip_op, test_clip_op, clear_clip_op, bool),
    (escape, set_escape, test_escape, clear_escape, bool),
    (grid, set_grid, test_grid, clear_grid, bool),
    (labelling, set_labelling, test_labelling, clear_labelling, Labelling),
}
#[rustfmt::skip]
impl Plot3D {
    scalar_attr!(draw_title, set_draw_title, test_draw_title, clear_draw_title, bool, false, "which the Plot3D keeps to itself: its inner Plots have their own.");
    scalar_attr!(title_gap, set_title_gap, test_title_gap, clear_title_gap, f64, false, "which the Plot3D keeps to itself: its inner Plots have their own.");
    scalar_attr!(text_gap_type, set_text_gap_type, test_text_gap_type, clear_text_gap_type, TextGapType, false, "which the Plot3D keeps to itself: its inner Plots have their own.");
    scalar_attr!(grf, set_grf, test_grf, clear_grf, bool, false, "which the Plot3D keeps to itself: its inner Plots have their own.");
}

// The element styles (plot3d.c:7470), in the order C sets them again on a
// Plot3D read from a dump.
style_attrs! {
    copy_style_attrs;
    (style, set_style, test_style, clear_style, i32),
    (font, set_font, test_font, clear_font, i32),
    (colour, set_colour, test_colour, clear_colour, i32),
    (width, set_width, test_width, clear_width, f64),
    (size, set_size, test_size, clear_size, f64),
}

impl Plot3D {
    /// [`Plot::log_plot`] for world axis 1, 2 or 3: its value if set on the
    /// Plot3D, else the value of the inner Plot that labels the axis.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` when `axis` is not 1, 2 or 3.
    pub fn log_plot(&self, axis: usize) -> AstResult<bool> {
        Ok(self.log_plot_value(axis)? != 0)
    }

    /// Set [`log_plot`](Plot3D::log_plot) on the Plot3D and on the two
    /// inner Plots that show the axis, remapping each inner Plot's axis as
    /// [`Plot::set_log_plot`] does. Like a Plot's, it takes only axes 1 and
    /// 2. The Plot3D's own value changes only where its plotting area could
    /// be remapped, which it never can: a value the Plot3D already reports
    /// is stored, and any other leaves the Plot3D's own value as it was,
    /// while the inner Plots take the new one.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` when `axis` is not 1 or 2.
    /// - Any error from remapping an inner Plot or bringing the inner Plots
    ///   up to date.
    // C: MAKE_SET(LogPlot), whose parent is Plot's SetLogPlot (plot.c:25535)
    // on the Plot part, reading the current value through the vtab, so
    // through Plot3D's getter, and toggling the Plot part's dummy plot box,
    // which spans zero and so never toggles.
    pub fn set_log_plot(&mut self, axis: usize, value: bool) -> AstResult<()> {
        self.with_inner_plot_update(|p| p.forward_log_plot(axis, value))
    }

    /// Whether [`log_plot`](Plot3D::log_plot) is set on the Plot3D.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` when `axis` is not 1, 2 or 3.
    pub fn test_log_plot(&self, axis: usize) -> AstResult<bool> {
        self.plot_axis("Test", "LogPlot", axis)?;
        self.plot.test_log_plot(axis)
    }

    /// Clear [`log_plot`](Plot3D::log_plot) on the Plot3D and on the two
    /// inner Plots that show the axis, remapping each inner Plot's axis if
    /// its value changes, as [`Plot::clear_log_plot`] does. Like a Plot's,
    /// it takes only axes 1 and 2.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` when `axis` is not 1 or 2.
    /// - Any error from remapping an inner Plot or bringing the inner Plots
    ///   up to date.
    // C: MAKE_CLEAR(LogPlot), whose parent is Plot's ClearLogPlot
    // (plot.c:6993) on the Plot part, reading the new value through
    // Plot3D's getter.
    pub fn clear_log_plot(&mut self, axis: usize) -> AstResult<()> {
        self.with_inner_plot_update(|p| {
            let i = Plot::log_plot_axis_in("Plot3D", "Clear", axis)?;
            if let Some(oldval) = p.plot.attrs.log_plot[i] {
                p.plot.attrs.log_plot[i] = None;
                let newval = p.log_plot(axis)?;
                if (oldval != 0) != newval && !p.plot.toggle_log_lin(axis, oldval != 0)? {
                    p.plot.attrs.log_plot[i] = Some(oldval);
                }
            }
            for (plane, axis2d) in p.axis_targets(Which::Both, i)? {
                p.plane_mut(plane).clear_log_plot(axis2d)?;
            }
            Ok(())
        })
    }
}

impl Plot3D {
    /// The RootCorner attribute: the corner of the graphics box at which
    /// the three annotated edges meet, so that a grid puts its tick marks
    /// and labels on the edges that meet there.
    ///
    /// The default is [`RootCorner::LLL`], the corner at the lower limit
    /// of every graphics axis.
    #[doc(alias = "RootCorner")]
    // C: GetRootCorner, astMAKE_GET with -1 for unset reading as 0.
    pub fn root_corner(&self) -> RootCorner {
        self.root_corner.unwrap_or(RootCorner::LLL)
    }

    /// Set [`root_corner`](Plot3D::root_corner), moving the inner Plots'
    /// labelled edges to the new corner and mirroring each Plot whose face
    /// of the graphics box moves to the other side, so that it reads
    /// correctly from outside the box.
    ///
    /// # Errors
    ///
    /// Any error from finding the inner Plots' default edges or bringing
    /// them up to date; the corner is set all the same.
    // C: SetRootCorner (plot3d.c:5976), which calls ChangeRootCorner from
    // the current value even when it is the same, and then stores the new
    // one whatever the status; VSet then runs UpdatePlots.
    pub fn set_root_corner(&mut self, corner: RootCorner) -> AstResult<()> {
        self.with_inner_plot_update(|p| {
            let changed = p.change_root_corner(p.root_corner(), corner);
            p.root_corner = Some(corner);
            changed
        })
    }

    /// Whether [`root_corner`](Plot3D::root_corner) is set.
    pub fn test_root_corner(&self) -> bool {
        self.root_corner.is_some()
    }

    /// Clear [`root_corner`](Plot3D::root_corner), moving the inner Plots'
    /// labelled edges to the default corner if that is a change.
    ///
    /// # Errors
    ///
    /// Any error from finding the inner Plots' default edges or bringing
    /// them up to date.
    // C: ClearRootCorner (plot3d.c:2461), then Clear's UpdatePlots.
    pub fn clear_root_corner(&mut self) -> AstResult<()> {
        self.with_inner_plot_update(|p| {
            let old = p.root_corner();
            p.root_corner = None;
            let new = p.root_corner();
            if old != new {
                p.change_root_corner(old, new)?;
            }
            Ok(())
        })
    }

    /// The 0-based index of a 1-based axis of Norm.
    // C: the axis check of MAKE_GET3 and the other Norm macros
    // (plot3d.c:273 onwards).
    pub(crate) fn norm_axis(op: &str, axis: i64) -> AstResult<usize> {
        if !(1..=3).contains(&axis) {
            return Err(AstError::new(
                ErrorCode::Axiin,
                format!(
                    "ast{op}Norm(Plot3D): Index ({axis}) is invalid for attribute Norm - it \
                     should be in the range 1 to 3."
                ),
            ));
        }
        Ok(axis as usize - 1)
    }

    /// One component of the Norm attribute: together, the three components
    /// are a vector in graphics coordinates normal to the plane on which
    /// the Plot3D draws text and markers. The length of the vector does not
    /// matter, but drawing text or markers with a vector of zero length is
    /// an error.
    ///
    /// The default is 1.0 for each component.
    ///
    /// This method takes the method-call syntax `plot3d.norm(axis)`, so the
    /// Frame method that normalises coordinates is called as
    /// `Frame::norm(&plot3d, &mut coords)`.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` when `axis` is not 1, 2 or 3.
    #[doc(alias = "Norm")]
    pub fn norm(&self, axis: usize) -> AstResult<f64> {
        let i = Self::norm_axis("Get", i64::try_from(axis).unwrap_or(i64::MAX))?;
        Ok(self.norm[i].unwrap_or(1.0))
    }

    /// Set one component of [`norm`](Plot3D::norm). Setting `BAD_VALUE`
    /// leaves it unset.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` when `axis` is not 1, 2 or 3.
    /// - Any error from bringing the inner Plots up to date.
    pub fn set_norm(&mut self, axis: usize, value: f64) -> AstResult<()> {
        self.with_inner_plot_update(|p| {
            let i = Self::norm_axis("Set", i64::try_from(axis).unwrap_or(i64::MAX))?;
            p.norm[i] = (value != BAD_VALUE).then_some(value);
            Ok(())
        })
    }

    /// Whether one component of [`norm`](Plot3D::norm) is set.
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` when `axis` is not 1, 2 or 3.
    pub fn test_norm(&self, axis: usize) -> AstResult<bool> {
        let i = Self::norm_axis("Test", i64::try_from(axis).unwrap_or(i64::MAX))?;
        Ok(self.norm[i].is_some())
    }

    /// Clear one component of [`norm`](Plot3D::norm).
    ///
    /// # Errors
    ///
    /// - `ErrorCode::Axiin` when `axis` is not 1, 2 or 3.
    /// - Any error from bringing the inner Plots up to date.
    pub fn clear_norm(&mut self, axis: usize) -> AstResult<()> {
        self.with_inner_plot_update(|p| {
            let i = Self::norm_axis("Clear", i64::try_from(axis).unwrap_or(i64::MAX))?;
            p.norm[i] = None;
            Ok(())
        })
    }
}

// A Plot3D's dump writes its Plot part with the values its own getters give.
impl crate::plot::serial::DumpedAxisValues for Plot3D {
    fn min_tick(&self, axis: usize) -> AstResult<i32> {
        Plot3D::min_tick(self, axis)
    }
    fn abbreviate(&self, axis: usize) -> AstResult<bool> {
        Plot3D::abbreviate(self, axis)
    }
    fn log_plot(&self, axis: usize) -> AstResult<i32> {
        self.log_plot_value(axis)
    }
    fn log_ticks(&self, axis: usize) -> AstResult<bool> {
        Plot3D::log_ticks(self, axis)
    }
    fn log_label(&self, axis: usize) -> AstResult<bool> {
        Plot3D::log_label(self, axis)
    }
    fn label_up(&self, axis: usize) -> AstResult<bool> {
        Plot3D::label_up(self, axis)
    }
    fn draw_axes(&self, axis: usize) -> AstResult<bool> {
        Plot3D::draw_axes(self, axis)
    }
    fn label_units(&self, axis: usize) -> AstResult<bool> {
        Plot3D::label_units(self, axis)
    }
    fn min_tick_len(&self, axis: usize) -> AstResult<f64> {
        Plot3D::min_tick_len(self, axis)
    }
    fn maj_tick_len(&self, axis: usize) -> AstResult<f64> {
        Plot3D::maj_tick_len(self, axis)
    }
    fn num_lab(&self, axis: usize) -> AstResult<bool> {
        Plot3D::num_lab(self, axis)
    }
    fn num_lab_gap(&self, axis: usize) -> AstResult<f64> {
        Plot3D::num_lab_gap(self, axis)
    }
    fn text_lab(&self, axis: usize) -> AstResult<bool> {
        Plot3D::text_lab(self, axis)
    }
    fn text_lab_gap(&self, axis: usize) -> AstResult<f64> {
        Plot3D::text_lab_gap(self, axis)
    }
}
