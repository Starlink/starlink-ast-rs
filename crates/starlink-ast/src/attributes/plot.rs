// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The attributes of a Plot.
//!
//! A per-axis attribute given without an index (`Gap=10`) is set on every
//! axis, and read from the first. A per-element attribute (`Colour(Axes)`)
//! names its element by any unambiguous abbreviation, and a group of
//! elements (`Axes`) sets each member; without an element it is set on every
//! single element, and read from the border (Style, Width) or the axis
//! labels (Font, Colour, Size).
//!
//! The attributes whose defaults depend on what a grid draws (Grid, Border,
//! Labelling, Edge, Gap, Centre and the rest) read, when not set, as the
//! value a grid would use: getting one works the grid out without drawing,
//! through a logging graphics backend with no output, which is what the C
//! library linked with its logging graphics module gives.
//! [`Plot::get_attribute_with_grf`] gets them through another backend.
//!
//! Any other name goes to the Plot as a FrameSet.
//!
//! A Plot3D's names that are a Plot's come here too, and reach the Plot3D's
//! own accessors, which pass each setting on to its inner Plots.
// C: plot.c SetAttrib, GetAttrib, TestAttrib and ClearAttrib, whose parent is
// FrameSet; the GetUsed* functions run astGrid with Ink cleared.

use super::frameset::{FrameSetClass, frameset_clear, frameset_get, frameset_set, frameset_test};
use super::{
    axis_double_value, axis_int_value, axis_name, double_value, fmt_double, fmt_int, int_value,
    keyword_value, scan_whole,
};
use crate::error::{AstError, AstResult, ErrorCode};
use crate::grf::{Grf, LogGrf};
use crate::mappings::Mapping;
use crate::plot::{Clip, Edge, Labelling, Plot, PlotElement, TextGapType, UsedState};
use crate::plot3d::Plot3D;

/// A Plot setter's or clearer's result, which is `()` for one that cannot
/// fail.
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

/// The accessors of a class that is a Plot, as the attribute functions of
/// this file reach them: a Plot's own, or a Plot3D's, which pass a setting
/// on to its inner Plots and read a per-axis value it does not have from the
/// inner Plot that labels the axis. Each setter and clearer reports through
/// a result, whether or not the class's can fail.
// C: plot.c's SetAttrib and the rest call each accessor through the object's
// virtual function table, so a Plot3D's string reaches its own accessors.
macro_rules! plot_class {
    (
        scalars: [$(($sg:ident, $ss:ident, $st:ident, $sc:ident, $sty:ty)),* $(,)?],
        axes: [$(($ag:ident, $as:ident, $at:ident, $ac:ident, $aty:ty)),* $(,)?],
        styles: [$(($eg:ident, $es:ident, $et:ident, $ec:ident, $ety:ty)),* $(,)?] $(,)?
    ) => {
        pub(crate) trait PlotClass: FrameSetClass + Mapping {
            $(
                fn $sg(&self) -> $sty;
                fn $ss(&mut self, value: $sty) -> AstResult<()>;
                fn $st(&self) -> bool;
                fn $sc(&mut self) -> AstResult<()>;
            )*
            $(
                fn $ag(&self, axis: usize) -> AstResult<$aty>;
                fn $as(&mut self, axis: usize, value: $aty) -> AstResult<()>;
                fn $at(&self, axis: usize) -> AstResult<bool>;
                fn $ac(&mut self, axis: usize) -> AstResult<()>;
            )*
            $(
                fn $eg(&self, element: PlotElement) -> $ety;
                fn $es(&mut self, element: PlotElement, value: $ety) -> AstResult<()>;
                fn $et(&self, element: PlotElement) -> bool;
                fn $ec(&mut self, element: PlotElement) -> AstResult<()>;
            )*
        }

        plot_class!(@impl Plot;
            [$(($sg, $ss, $st, $sc, $sty)),*]
            [$(($ag, $as, $at, $ac, $aty)),*]
            [$(($eg, $es, $et, $ec, $ety)),*]);
        plot_class!(@impl Plot3D;
            [$(($sg, $ss, $st, $sc, $sty)),*]
            [$(($ag, $as, $at, $ac, $aty)),*]
            [$(($eg, $es, $et, $ec, $ety)),*]);
    };
    (@impl $class:ident;
        [$(($sg:ident, $ss:ident, $st:ident, $sc:ident, $sty:ty)),*]
        [$(($ag:ident, $as:ident, $at:ident, $ac:ident, $aty:ty)),*]
        [$(($eg:ident, $es:ident, $et:ident, $ec:ident, $ety:ty)),*]
    ) => {
        impl PlotClass for $class {
            $(
                fn $sg(&self) -> $sty {
                    $class::$sg(self)
                }
                fn $ss(&mut self, value: $sty) -> AstResult<()> {
                    $class::$ss(self, value).done()
                }
                fn $st(&self) -> bool {
                    $class::$st(self)
                }
                fn $sc(&mut self) -> AstResult<()> {
                    $class::$sc(self).done()
                }
            )*
            $(
                fn $ag(&self, axis: usize) -> AstResult<$aty> {
                    $class::$ag(self, axis)
                }
                fn $as(&mut self, axis: usize, value: $aty) -> AstResult<()> {
                    $class::$as(self, axis, value)
                }
                fn $at(&self, axis: usize) -> AstResult<bool> {
                    $class::$at(self, axis)
                }
                fn $ac(&mut self, axis: usize) -> AstResult<()> {
                    $class::$ac(self, axis).done()
                }
            )*
            $(
                fn $eg(&self, element: PlotElement) -> $ety {
                    $class::$eg(self, element)
                }
                fn $es(&mut self, element: PlotElement, value: $ety) -> AstResult<()> {
                    $class::$es(self, element, value).done()
                }
                fn $et(&self, element: PlotElement) -> bool {
                    $class::$et(self, element)
                }
                fn $ec(&mut self, element: PlotElement) -> AstResult<()> {
                    $class::$ec(self, element).done()
                }
            )*
        }
    };
}

plot_class! {
    scalars: [
        (tol, set_tol, test_tol, clear_tol, f64),
        (grid, set_grid, test_grid, clear_grid, bool),
        (tick_all, set_tick_all, test_tick_all, clear_tick_all, bool),
        (force_exterior, set_force_exterior, test_force_exterior, clear_force_exterior, bool),
        (invisible, set_invisible, test_invisible, clear_invisible, bool),
        (border, set_border, test_border, clear_border, bool),
        (clip_op, set_clip_op, test_clip_op, clear_clip_op, bool),
        (draw_title, set_draw_title, test_draw_title, clear_draw_title, bool),
        (escape, set_escape, test_escape, clear_escape, bool),
        (clip, set_clip, test_clip, clear_clip, Clip),
        (grf, set_grf, test_grf, clear_grf, bool),
        (title_gap, set_title_gap, test_title_gap, clear_title_gap, f64),
        (labelling, set_labelling, test_labelling, clear_labelling, Labelling),
        (text_gap_type, set_text_gap_type, test_text_gap_type, clear_text_gap_type, TextGapType),
    ],
    axes: [
        (draw_axes, set_draw_axes, test_draw_axes, clear_draw_axes, bool),
        (abbreviate, set_abbreviate, test_abbreviate, clear_abbreviate, bool),
        (label_up, set_label_up, test_label_up, clear_label_up, bool),
        (log_plot, set_log_plot, test_log_plot, clear_log_plot, bool),
        (log_ticks, set_log_ticks, test_log_ticks, clear_log_ticks, bool),
        (log_label, set_log_label, test_log_label, clear_log_label, bool),
        (num_lab, set_num_lab, test_num_lab, clear_num_lab, bool),
        (min_tick, set_min_tick, test_min_tick, clear_min_tick, i32),
        (text_lab, set_text_lab, test_text_lab, clear_text_lab, bool),
        (label_units, set_label_units, test_label_units, clear_label_units, bool),
        (label_at, set_label_at, test_label_at, clear_label_at, f64),
        (tick_centre, set_tick_centre, test_tick_centre, clear_tick_centre, f64),
        (tick_gap, set_tick_gap, test_tick_gap, clear_tick_gap, f64),
        (log_gap, set_log_gap, test_log_gap, clear_log_gap, f64),
        (num_lab_gap, set_num_lab_gap, test_num_lab_gap, clear_num_lab_gap, f64),
        (text_lab_gap, set_text_lab_gap, test_text_lab_gap, clear_text_lab_gap, f64),
        (maj_tick_len, set_maj_tick_len, test_maj_tick_len, clear_maj_tick_len, f64),
        (min_tick_len, set_min_tick_len, test_min_tick_len, clear_min_tick_len, f64),
        (edge, set_edge, test_edge, clear_edge, Edge),
    ],
    styles: [
        (style, set_style, test_style, clear_style, i32),
        (font, set_font, test_font, clear_font, i32),
        (colour, set_colour, test_colour, clear_colour, i32),
        (width, set_width, test_width, clear_width, f64),
        (size, set_size, test_size, clear_size, f64),
    ],
}

/// The names of the graphical elements, in the order of [`PlotElement`].
// C: GrfLabels (plot.c).
const GRF_LABELS: &str = "Border Curves Title Markers Strings Axis1 Axis2 Axis3 NumLab1 NumLab2 \
                          NumLab3 TextLab1 TextLab2 TextLab3 Ticks1 Ticks2 Ticks3 Grid1 Grid2 \
                          Grid3 Axes NumLab TextLab Grid Ticks";

/// C's `Ustrncmp( a, b, n ) == 0` in plot.c: the first `n` characters of
/// `a` and `b` agree, ignoring case, where a string that ends before `n`
/// agrees only with another that ends at the same place.
fn ustrn_eq(a: &[u8], b: &[u8], n: usize) -> bool {
    for i in 0..n {
        match (a.get(i), b.get(i)) {
            (None, None) => return true,
            (Some(x), Some(y)) if x.eq_ignore_ascii_case(y) => {}
            _ => return false,
        }
    }
    true
}

/// The index in the space-separated `list` of the option `test` names, by
/// a unique abbreviation or in full; an error naming `text` if it names
/// none or several.
// C: plot.c FullForm.
pub(crate) fn full_form(
    list: &str,
    test: &str,
    text: &str,
    method: &str,
    class: &str,
) -> AstResult<usize> {
    let len = super::chr_len(test);
    let mut found = None;
    let mut nmatch = 0;
    for (i, option) in list.split(' ').filter(|o| !o.is_empty()).enumerate() {
        if ustrn_eq(test.as_bytes(), option.as_bytes(), len) {
            found = Some(i);
            if super::chr_len(option) == len {
                nmatch = 1;
                break;
            }
            nmatch += 1;
        }
    }
    let shown = (&test[..len], &text[..super::chr_len(text)]);
    match (nmatch, found) {
        (1, Some(i)) => Ok(i),
        (0, _) | (_, None) => Err(AstError::new(
            ErrorCode::Opt,
            format!(
                "{method}({class}): Option '{}' is unknown in '{}'.",
                shown.0, shown.1
            ),
        )),
        _ => Err(AstError::new(
            ErrorCode::Opt,
            format!(
                "{method}({class}): Option '{}' is ambiguous in '{}'.",
                shown.0, shown.1
            ),
        )),
    }
}

/// The per-element attributes: name in a setting, and the setter, getter,
/// test and clear, by `which`.
#[derive(Clone, Copy, PartialEq)]
enum StyleAttr {
    Style,
    Font,
    Colour,
    Width,
    Size,
}

impl StyleAttr {
    /// The attribute a name starts with, and the name as C's FullForm error
    /// quotes it on a set (C writes "Colour" or "Color" as given).
    fn from_name(name: &str) -> Option<(Self, &'static str)> {
        Some(match name {
            "style" => (StyleAttr::Style, "Style"),
            "font" => (StyleAttr::Font, "Font"),
            "colour" => (StyleAttr::Colour, "Colour"),
            "color" => (StyleAttr::Colour, "Color"),
            "width" => (StyleAttr::Width, "Width"),
            "size" => (StyleAttr::Size, "Size"),
            _ => return None,
        })
    }

    /// Whether the value is an integer (Style, Font, Colour) or a real.
    fn is_int(self) -> bool {
        !matches!(self, StyleAttr::Width | StyleAttr::Size)
    }

    /// The element an unindexed get or test reads.
    fn default_element(self) -> PlotElement {
        match self {
            StyleAttr::Style | StyleAttr::Width => PlotElement::Border,
            _ => PlotElement::TextLab,
        }
    }

    fn set<P: PlotClass + ?Sized>(
        self,
        plot: &mut P,
        element: PlotElement,
        value: f64,
    ) -> AstResult<()> {
        match self {
            StyleAttr::Style => plot.set_style(element, value as i32),
            StyleAttr::Font => plot.set_font(element, value as i32),
            StyleAttr::Colour => plot.set_colour(element, value as i32),
            StyleAttr::Width => plot.set_width(element, value),
            StyleAttr::Size => plot.set_size(element, value),
        }
    }

    fn get<P: PlotClass + ?Sized>(self, plot: &P, element: PlotElement) -> String {
        match self {
            StyleAttr::Style => fmt_int(plot.style(element)),
            StyleAttr::Font => fmt_int(plot.font(element)),
            StyleAttr::Colour => fmt_int(plot.colour(element)),
            StyleAttr::Width => fmt_double(plot.width(element)),
            StyleAttr::Size => fmt_double(plot.size(element)),
        }
    }

    fn test<P: PlotClass + ?Sized>(self, plot: &P, element: PlotElement) -> bool {
        match self {
            StyleAttr::Style => plot.test_style(element),
            StyleAttr::Font => plot.test_font(element),
            StyleAttr::Colour => plot.test_colour(element),
            StyleAttr::Width => plot.test_width(element),
            StyleAttr::Size => plot.test_size(element),
        }
    }

    fn clear<P: PlotClass + ?Sized>(self, plot: &mut P, element: PlotElement) -> AstResult<()> {
        match self {
            StyleAttr::Style => plot.clear_style(element),
            StyleAttr::Font => plot.clear_font(element),
            StyleAttr::Colour => plot.clear_colour(element),
            StyleAttr::Width => plot.clear_width(element),
            StyleAttr::Size => plot.clear_size(element),
        }
    }
}

/// The single elements, which an unindexed set or clear acts on.
fn single_elements() -> &'static [PlotElement] {
    &PlotElement::ALL[..20]
}

/// The element a label names, by FullForm over C's element names, for an
/// object of class `class`.
fn element(label: &str, text: &str, method: &str, class: &str) -> AstResult<PlotElement> {
    full_form(GRF_LABELS, label, text, method, class).map(|i| PlotElement::ALL[i])
}

/// The style attribute and element label of a name of the form
/// `"style(%20[^()])"`, as a get, test or clear is given it.
fn style_name(name: &str) -> Option<(StyleAttr, &str)> {
    let open = name.find('(')?;
    let (attr, _) = StyleAttr::from_name(&name[..open])?;
    let scan = scan_whole(name, &format!("{}(%20[^()])%n", &name[..open]), 1)?;
    Some((attr, &name[open + 1..open + 1 + scan.text(0).len()]))
}

/// The per-axis attributes a setting without an index sets on every axis.
type AxisSetter<P, T> = fn(&mut P, usize, T) -> AstResult<()>;
/// A setter of a flag of the Plot as a whole.
type FlagSetter<P> = fn(&mut P, bool) -> AstResult<()>;
/// A test of an attribute of the Plot as a whole.
type FlagTest<P> = fn(&P) -> bool;
/// A clear of an attribute of the Plot as a whole.
type Clearer<P> = fn(&mut P) -> AstResult<()>;

/// The integer per-axis attributes, by name.
fn int_axis_setter<P: PlotClass>(name: &str) -> Option<AxisSetter<P, i32>> {
    Some(match name {
        "drawaxes" => |p, a, v| p.set_draw_axes(a, v != 0),
        "abbrev" => |p, a, v| p.set_abbreviate(a, v != 0),
        "labelup" => |p, a, v| p.set_label_up(a, v != 0),
        "logplot" => |p, a, v| p.set_log_plot(a, v != 0),
        "logticks" => |p, a, v| p.set_log_ticks(a, v != 0),
        "loglabel" => |p, a, v| p.set_log_label(a, v != 0),
        "numlab" => |p, a, v| p.set_num_lab(a, v != 0),
        "mintick" => |p, a, v| p.set_min_tick(a, v),
        "textlab" => |p, a, v| p.set_text_lab(a, v != 0),
        "labelunits" => |p, a, v| p.set_label_units(a, v != 0),
        _ => return None,
    })
}

/// The floating point per-axis attributes, by name. LabelAt and Centre
/// take an index always.
fn double_axis_setter<P: PlotClass>(name: &str) -> Option<(AxisSetter<P, f64>, bool)> {
    Some(match name {
        "labelat" => (|p: &mut P, a, v| p.set_label_at(a, v), false),
        "centre" => (|p: &mut P, a, v| p.set_tick_centre(a, v), false),
        "gap" => (|p: &mut P, a, v| p.set_tick_gap(a, v), true),
        "loggap" => (|p: &mut P, a, v| p.set_log_gap(a, v), true),
        "numlabgap" => (|p: &mut P, a, v| p.set_num_lab_gap(a, v), true),
        "textlabgap" => (|p: &mut P, a, v| p.set_text_lab_gap(a, v), true),
        "majticklen" => (|p: &mut P, a, v| p.set_maj_tick_len(a, v), true),
        "minticklen" => (|p: &mut P, a, v| p.set_min_tick_len(a, v), true),
        _ => return None,
    })
}

/// C's order of the per-axis arms in SetAttrib does not matter: each
/// matches a distinct name. These are the names of both tables.
const INT_AXIS: [&str; 10] = [
    "drawaxes",
    "abbrev",
    "labelup",
    "logplot",
    "logticks",
    "loglabel",
    "numlab",
    "mintick",
    "textlab",
    "labelunits",
];
const DOUBLE_AXIS: [&str; 8] = [
    "labelat",
    "centre",
    "gap",
    "loggap",
    "numlabgap",
    "textlabgap",
    "majticklen",
    "minticklen",
];

/// The number of axes an unindexed setting is applied to.
fn nax<P: PlotClass>(plot: &P) -> usize {
    Mapping::nin(plot)
}

/// Plot's `SetAttrib`.
pub(crate) fn plot_set<P: PlotClass>(plot: &mut P, setting: &str) -> AstResult<()> {
    let class = plot.attr_class();
    if let Some(v) = double_value(setting, "tol") {
        return plot.set_tol(v);
    }
    let flags: [(&str, FlagSetter<P>); 8] = [
        ("grid", P::set_grid),
        ("tickall", P::set_tick_all),
        ("forceexterior", P::set_force_exterior),
        ("invisible", P::set_invisible),
        ("border", P::set_border),
        ("clipop", P::set_clip_op),
        ("drawtitle", P::set_draw_title),
        ("escape", P::set_escape),
    ];
    for (name, set) in flags {
        if let Some(v) = int_value(setting, name) {
            return set(plot, v != 0);
        }
    }
    if let Some(v) = int_value(setting, "clip") {
        return plot.set_clip(v.try_into()?);
    }
    if let Some(v) = int_value(setting, "grf") {
        return plot.set_grf(v != 0);
    }
    for name in INT_AXIS {
        let set = int_axis_setter::<P>(name).expect("a named setter");
        if let Some(v) = int_value(setting, name) {
            for axis in 1..=nax(plot) {
                set(plot, axis, v)?;
            }
            return Ok(());
        }
        if let Some((axis, v)) = axis_int_value(setting, name) {
            return set(plot, usize::try_from(axis).unwrap_or(0), v);
        }
    }
    if let Some(scan) = scan_whole(setting, "edge(%d)= %n%*s %n", 1) {
        let value = &setting[scan.count(1)..];
        let edge = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom]
            [full_form("left right top bottom", value, setting, "astSet", class)?];
        return plot.set_edge(usize::try_from(scan.int(0)).unwrap_or(0), edge);
    }
    for name in DOUBLE_AXIS {
        let (set, unindexed) = double_axis_setter::<P>(name).expect("a named setter");
        if unindexed && let Some(v) = double_value(setting, name) {
            for axis in 1..=nax(plot) {
                set(plot, axis, v)?;
            }
            return Ok(());
        }
        if let Some((axis, v)) = axis_double_value(setting, name) {
            return set(plot, usize::try_from(axis).unwrap_or(0), v);
        }
    }
    for name in ["style", "font", "colour", "color", "width", "size"] {
        let (attr, quoted) = StyleAttr::from_name(name).expect("a style name");
        let unindexed = if attr.is_int() {
            int_value(setting, name).map(f64::from)
        } else {
            double_value(setting, name)
        };
        if let Some(v) = unindexed {
            for &element in single_elements() {
                attr.set(plot, element, v)?;
            }
            return Ok(());
        }
        let conv = if attr.is_int() { "%d" } else { "%lg" };
        if let Some(scan) = scan_whole(setting, &format!("{name}(%20[^()])= {conv} %n"), 2) {
            let element = element(scan.text(0), quoted, "astSet", class)?;
            let v = if attr.is_int() {
                f64::from(scan.int(1))
            } else {
                scan.double(1)
            };
            return attr.set(plot, element, v);
        }
    }
    if let Some(v) = double_value(setting, "titlegap") {
        return plot.set_title_gap(v);
    }
    if let Some(v) = keyword_value(setting, "labelling") {
        let i = full_form("exterior interior", v, setting, "astSet", class)?;
        return plot.set_labelling([Labelling::Exterior, Labelling::Interior][i]);
    }
    if let Some(v) = keyword_value(setting, "textgaptype") {
        let i = full_form("box plot", v, setting, "astSet", class)?;
        return plot.set_text_gap_type([TextGapType::Box, TextGapType::Plot][i]);
    }
    frameset_set(plot, setting)
}

/// A 1-based axis index checked as C's GetUsed functions check it.
fn used_axis_index<P: PlotClass>(plot: &P, axis: i32, name: &str) -> AstResult<usize> {
    let nin = nax(plot).min(3);
    match usize::try_from(axis) {
        Ok(a) if a >= 1 && a <= nin => Ok(a),
        _ => Err(AstError::new(
            ErrorCode::Axiin,
            format!(
                "astGetUsed{name}({}): Index ({axis}) is invalid for attribute {name} - it \
                 should be in the range 1 to {nin}.",
                plot.attr_class()
            ),
        )),
    }
}

/// The values an invisible grid records, worked out through `grf` on a
/// copy of the Plot.
// C's GetUsed* functions run astGrid on the Plot itself. A grid that fails
// returns before clearing the LogTicks and LogLabel values it set while it
// worked, and the Plot keeps them; the port's grid puts them back
// (plot/grid.rs), and a copy leaves the Plot as it was either way.
fn used(plot: &Plot, grf: &mut dyn Grf) -> AstResult<UsedState> {
    plot.clone().used_state(grf)
}

/// Where Plot's `GetAttrib` finds the values an invisible grid records,
/// read for an attribute that is not set, given the attribute's name as the
/// AST documentation spells it.
pub(crate) type UsedSource<'a> = dyn FnMut(&str) -> AstResult<UsedState> + 'a;

/// The name of an edge from its recorded code, `<bad>` for a code that is
/// no edge, such as the unset value.
// C: Plot's GetAttrib for Edge(axis), plot.c:16222.
fn used_edge_name(code: i32) -> &'static str {
    match code {
        0 => "left",
        1 => "top",
        2 => "right",
        3 => "bottom",
        _ => "<bad>",
    }
}

/// Plot's `GetAttrib`, with the backend that used values are worked out
/// through.
pub(crate) fn plot_get_with(plot: &Plot, name: &str, grf: &mut dyn Grf) -> AstResult<String> {
    plot_get_using(plot, name, &mut |_| used(plot, grf))
}

/// Plot's `GetAttrib`, with `used` giving the values a grid uses.
pub(crate) fn plot_get_using<P: PlotClass>(
    plot: &P,
    name: &str,
    used: &mut UsedSource<'_>,
) -> AstResult<String> {
    let class = plot.attr_class();
    let flag = |v: bool| fmt_int(i32::from(v));
    // An axis named by an index, or axis 1 for the unindexed form of a
    // per-axis attribute.
    let axis_of = |attr: &str, unindexed: bool| -> Option<i32> {
        if unindexed && name == attr {
            return Some(1);
        }
        axis_name(name, attr)
    };
    match name {
        "tol" => return Ok(fmt_double(plot.tol())),
        "grid" => {
            return Ok(if plot.test_grid() {
                flag(plot.grid())
            } else {
                fmt_int(used("Grid")?.grid)
            });
        }
        "tickall" => return Ok(flag(plot.tick_all())),
        "forceexterior" => return Ok(flag(plot.force_exterior())),
        "invisible" => return Ok(flag(plot.invisible())),
        "border" => {
            return Ok(if plot.test_border() {
                flag(plot.border())
            } else {
                fmt_int(used("Border")?.border)
            });
        }
        "clipop" => return Ok(flag(plot.clip_op())),
        "clip" => return Ok(fmt_int(plot.clip() as i32)),
        "grf" => return Ok(flag(plot.grf())),
        "drawtitle" => return Ok(flag(plot.draw_title())),
        "escape" => return Ok(flag(plot.escape())),
        "titlegap" => return Ok(fmt_double(plot.title_gap())),
        "labelling" => {
            // C: any recorded value but 0 reads as interior.
            let l = if plot.test_labelling() {
                plot.labelling()
            } else if used("Labelling")?.labelling != 0 {
                Labelling::Interior
            } else {
                Labelling::Exterior
            };
            return Ok(l.name().to_string());
        }
        "textgaptype" => return Ok(plot.text_gap_type().name().to_string()),
        _ => {}
    }
    // Per-axis values a grid chooses when they are not set, each set value
    // formatted by the first formatter and each recorded one by the second.
    // C checks the index in its GetUsed function, which names itself in the
    // error.
    macro_rules! used_axis {
        ($attr:literal, $name:literal, $unindexed:expr, $test:ident, $get:ident, $field:ident,
         $fmt:expr, $ufmt:expr) => {
            if let Some(axis) = axis_of($attr, $unindexed) {
                let axis = used_axis_index(plot, axis, $name)?;
                return Ok(if plot.$test(axis)? {
                    $fmt(plot.$get(axis)?)
                } else {
                    $ufmt(used($name)?.$field[axis - 1])
                });
            }
        };
    }
    used_axis!(
        "labelat",
        "LabelAt",
        false,
        test_label_at,
        label_at,
        label_at,
        fmt_double,
        fmt_double
    );
    used_axis!(
        "centre",
        "Centre",
        false,
        test_tick_centre,
        tick_centre,
        centre,
        fmt_double,
        fmt_double
    );
    used_axis!(
        "gap",
        "Gap",
        true,
        test_tick_gap,
        tick_gap,
        gap,
        fmt_double,
        fmt_double
    );
    used_axis!(
        "loggap",
        "LogGap",
        true,
        test_log_gap,
        log_gap,
        log_gap,
        fmt_double,
        fmt_double
    );
    used_axis!(
        "loglabel",
        "LogLabel",
        true,
        test_log_label,
        log_label,
        log_label,
        flag,
        fmt_int
    );
    used_axis!(
        "logticks",
        "LogTicks",
        true,
        test_log_ticks,
        log_ticks,
        log_ticks,
        flag,
        fmt_int
    );
    used_axis!(
        "mintick",
        "MinTick",
        true,
        test_min_tick,
        min_tick,
        min_tick,
        fmt_int,
        fmt_int
    );
    used_axis!(
        "textlab",
        "TextLab",
        true,
        test_text_lab,
        text_lab,
        text_lab,
        flag,
        fmt_int
    );
    used_axis!(
        "labelunits",
        "LabelUnits",
        true,
        test_label_units,
        label_units,
        label_units,
        flag,
        fmt_int
    );
    used_axis!(
        "majticklen",
        "MajTickLen",
        true,
        test_maj_tick_len,
        maj_tick_len,
        maj_tick_len,
        fmt_double,
        fmt_double
    );
    used_axis!(
        "edge",
        "Edge",
        false,
        test_edge,
        edge,
        edge,
        |e: Edge| e.name().to_string(),
        |c: i32| used_edge_name(c).to_string()
    );
    // Per-axis values that are their own.
    macro_rules! plain_axis {
        ($attr:literal, $get:ident, $fmt:expr) => {
            if let Some(axis) = axis_of($attr, true) {
                return Ok($fmt(plot.$get(usize::try_from(axis).unwrap_or(0))?));
            }
        };
    }
    plain_axis!("numlabgap", num_lab_gap, fmt_double);
    plain_axis!("textlabgap", text_lab_gap, fmt_double);
    plain_axis!("labelup", label_up, flag);
    plain_axis!("logplot", log_plot, flag);
    plain_axis!("numlab", num_lab, flag);
    plain_axis!("drawaxes", draw_axes, flag);
    plain_axis!("abbrev", abbreviate, flag);
    plain_axis!("minticklen", min_tick_len, fmt_double);
    if let Some((attr, _)) = StyleAttr::from_name(name) {
        return Ok(attr.get(plot, attr.default_element()));
    }
    if let Some((attr, label)) = style_name(name) {
        return Ok(attr.get(plot, element(label, name, "astGet", class)?));
    }
    frameset_get(plot, name)
}

/// Plot's `GetAttrib`, with used values worked out through a logging
/// backend that writes nowhere.
pub(crate) fn plot_get(plot: &Plot, name: &str) -> AstResult<String> {
    plot_get_with(plot, name, &mut LogGrf::new(std::io::sink()))
}

/// Plot's `TestAttrib`.
pub(crate) fn plot_test<P: PlotClass>(plot: &P, name: &str) -> AstResult<bool> {
    let simple: [(&str, FlagTest<P>); 14] = [
        ("tol", P::test_tol),
        ("grid", P::test_grid),
        ("tickall", P::test_tick_all),
        ("forceexterior", P::test_force_exterior),
        ("invisible", P::test_invisible),
        ("border", P::test_border),
        ("clipop", P::test_clip_op),
        ("clip", P::test_clip),
        ("grf", P::test_grf),
        ("drawtitle", P::test_draw_title),
        ("escape", P::test_escape),
        ("titlegap", P::test_title_gap),
        ("labelling", P::test_labelling),
        ("textgaptype", P::test_text_gap_type),
    ];
    if let Some((_, test)) = simple.iter().find(|(n, _)| *n == name) {
        return Ok(test(plot));
    }
    type AxisTest<P> = fn(&P, usize) -> AstResult<bool>;
    // C's TestAttrib has no arm for Centre, which goes on to the FrameSet
    // (c-library-quirks.md).
    let axes: [(&str, AxisTest<P>, bool); 18] = [
        ("drawaxes", P::test_draw_axes, true),
        ("abbrev", P::test_abbreviate, true),
        ("edge", P::test_edge, false),
        ("labelat", P::test_label_at, false),
        ("gap", P::test_tick_gap, true),
        ("loggap", P::test_log_gap, true),
        ("numlabgap", P::test_num_lab_gap, true),
        ("textlabgap", P::test_text_lab_gap, true),
        ("labelup", P::test_label_up, true),
        ("logplot", P::test_log_plot, true),
        ("logticks", P::test_log_ticks, true),
        ("loglabel", P::test_log_label, true),
        ("numlab", P::test_num_lab, true),
        ("mintick", P::test_min_tick, true),
        ("textlab", P::test_text_lab, true),
        ("labelunits", P::test_label_units, true),
        ("majticklen", P::test_maj_tick_len, true),
        ("minticklen", P::test_min_tick_len, true),
    ];
    for (attr, test, unindexed) in axes {
        if unindexed && name == attr {
            return test(plot, 1);
        }
        if let Some(axis) = axis_name(name, attr) {
            return test(plot, usize::try_from(axis).unwrap_or(0));
        }
    }
    if let Some((attr, _)) = StyleAttr::from_name(name) {
        return Ok(attr.test(plot, attr.default_element()));
    }
    if let Some((attr, label)) = style_name(name) {
        return Ok(attr.test(plot, element(label, name, "astTest", plot.attr_class())?));
    }
    frameset_test(plot, name)
}

/// Plot's `ClearAttrib`.
pub(crate) fn plot_clear<P: PlotClass>(plot: &mut P, name: &str) -> AstResult<()> {
    let simple: [(&str, Clearer<P>); 14] = [
        ("tol", P::clear_tol),
        ("grid", P::clear_grid),
        ("tickall", P::clear_tick_all),
        ("forceexterior", P::clear_force_exterior),
        ("invisible", P::clear_invisible),
        ("border", P::clear_border),
        ("clipop", P::clear_clip_op),
        ("clip", P::clear_clip),
        ("grf", P::clear_grf),
        ("drawtitle", P::clear_draw_title),
        ("escape", P::clear_escape),
        ("titlegap", P::clear_title_gap),
        ("labelling", P::clear_labelling),
        ("textgaptype", P::clear_text_gap_type),
    ];
    if let Some((_, clear)) = simple.iter().find(|(n, _)| *n == name) {
        return clear(plot);
    }
    type AxisClear<P> = fn(&mut P, usize) -> AstResult<()>;
    let axes: [(&str, AxisClear<P>, bool); 19] = [
        ("drawaxes", P::clear_draw_axes, true),
        ("abbrev", P::clear_abbreviate, true),
        ("edge", P::clear_edge, false),
        ("labelat", P::clear_label_at, false),
        ("centre", P::clear_tick_centre, false),
        ("gap", P::clear_tick_gap, true),
        ("loggap", P::clear_log_gap, true),
        ("numlabgap", P::clear_num_lab_gap, true),
        ("textlabgap", P::clear_text_lab_gap, true),
        ("labelup", P::clear_label_up, true),
        ("logplot", P::clear_log_plot, true),
        ("logticks", P::clear_log_ticks, true),
        ("loglabel", P::clear_log_label, true),
        ("numlab", P::clear_num_lab, true),
        ("mintick", P::clear_min_tick, true),
        ("textlab", P::clear_text_lab, true),
        ("labelunits", P::clear_label_units, true),
        ("majticklen", P::clear_maj_tick_len, true),
        ("minticklen", P::clear_min_tick_len, true),
    ];
    for (attr, clear, unindexed) in axes {
        if unindexed && name == attr {
            for axis in 1..=nax(plot) {
                clear(plot, axis)?;
            }
            return Ok(());
        }
        if let Some(axis) = axis_name(name, attr) {
            return clear(plot, usize::try_from(axis).unwrap_or(0));
        }
    }
    if let Some((attr, _)) = StyleAttr::from_name(name) {
        for &element in single_elements() {
            attr.clear(plot, element)?;
        }
        return Ok(());
    }
    if let Some((attr, label)) = style_name(name) {
        let element = element(label, name, "astClear", plot.attr_class())?;
        return attr.clear(plot, element);
    }
    frameset_clear(plot, name)
}
