// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Plot helpers: a Plot or Plot3D made from the boxes JavaScript gives, the
//! arguments of its drawing methods checked and converted, and the options of
//! an SVG backend and of a scene's projection.

use starlink_ast::attributes::Attributes;
use starlink_ast::coords::PointSet;
use starlink_ast::frames::Frame;
use starlink_ast::grf::{Justification, ProjectOptions, SvgOptions};
use starlink_ast::plot::Plot;
use starlink_ast::plot3d::Plot3D;

use crate::fault::{Fault, Outcome};
use crate::objects::javascript_number;

/// `values` as an array of `N`, or a [`Fault::Range`] naming `what`.
fn exactly<const N: usize>(values: &[f64], what: &str) -> Outcome<[f64; N]> {
    values
        .try_into()
        .map_err(|_| Fault::Range(format!("{what} has {} numbers, not {N}", values.len())))
}

/// A Plot of `frame`, a Frame, FrameSet, Plot or Plot3D, drawing in
/// `graphbox`, `[x1, y1, x2, y2]` in graphics coordinates, onto which the
/// box `basebox` of the base Frame maps, with `options` set as `set` sets
/// them.
pub fn new_plot(
    frame: &dyn Frame,
    graphbox: &[f64],
    basebox: &[f64],
    options: &str,
) -> Outcome<Plot> {
    let graphbox: [f64; 4] = exactly(graphbox, "graphbox")?;
    let basebox: [f64; 4] = exactly(basebox, "basebox")?;
    let mut plot = Plot::new(frame, graphbox.map(|v| v as f32), basebox)?;
    if !options.is_empty() {
        plot.set_attributes(options)?;
    }
    Ok(plot)
}

/// A Plot3D of `frame`, a Frame, FrameSet, Plot or Plot3D, drawing in
/// `graphbox`, `[x1, y1, z1, x2, y2, z2]` in graphics coordinates, onto which
/// the box `basebox` of the base Frame maps, with `options` set as `set` sets
/// them.
pub fn new_plot3d(
    frame: &dyn Frame,
    graphbox: &[f64],
    basebox: &[f64],
    options: &str,
) -> Outcome<Plot3D> {
    let graphbox: [f64; 6] = exactly(graphbox, "graphbox")?;
    let basebox: [f64; 6] = exactly(basebox, "basebox")?;
    let mut plot = Plot3D::new(frame, graphbox.map(|v| v as f32), basebox)?;
    if !options.is_empty() {
        plot.set_attributes(options)?;
    }
    Ok(plot)
}

/// Positions given one array per axis, `naxes` arrays of one length, as a
/// PointSet; `what` names them in a fault.
pub fn positions(columns: &[&[f64]], naxes: usize, what: &str) -> Outcome<PointSet> {
    if columns.len() != naxes {
        return Err(Fault::Range(format!(
            "{what} has {} arrays, not {naxes}: give one for each axis of the current Frame",
            columns.len()
        )));
    }
    let npoint = columns.first().map_or(0, |c| c.len());
    if let Some(column) = columns.iter().position(|c| c.len() != npoint) {
        return Err(Fault::Range(format!(
            "{what} array {} has {} values where array 1 has {npoint}",
            column + 1,
            columns[column].len()
        )));
    }
    Ok(PointSet::from_columns(columns)?)
}

/// The up vector of text: two numbers for a Plot, three for a Plot3D.
pub fn up_vector<const N: usize>(up: &[f64]) -> Outcome<[f32; N]> {
    Ok(exactly::<N>(up, "up")?.map(|v| v as f32))
}

/// The justification a two-character code names: one of `M`, `B`, `C`, `T`,
/// then one of `L`, `C`, `R`; any other is the library's error.
pub fn justification(code: &str) -> Outcome<Justification> {
    Ok(Justification::from_code(code)?)
}

/// A point or direction in three dimensions, three numbers, as single
/// precision; `what` names it in a fault.
pub fn vector3(values: &[f64], what: &str) -> Outcome<[f32; 3]> {
    Ok(exactly::<3>(values, what)?.map(|v| v as f32))
}

/// A scale, a finite number above zero; `what` names it in a fault.
pub fn positive(x: f64, what: &str) -> Outcome<f64> {
    if x.is_finite() && x > 0.0 {
        Ok(x)
    } else {
        Err(Fault::Range(format!(
            "{what} {} is not a finite number above zero",
            javascript_number(x)
        )))
    }
}

/// A size of an image or page, in pixels: a whole number from 1 to `u32::MAX`.
fn pixels(x: f64, what: &str) -> Outcome<u32> {
    if x.fract() == 0.0 && x >= 1.0 && x <= f64::from(u32::MAX) {
        Ok(x as u32)
    } else {
        Err(Fault::Range(format!(
            "{what} {} is not a whole number of pixels from 1 to {}",
            javascript_number(x),
            u32::MAX
        )))
    }
}

/// The options of an SVG backend, each the default where it is not given.
pub fn svg_options(
    width: Option<f64>,
    height: Option<f64>,
    erase_under_text: Option<bool>,
    equal_aspect: Option<bool>,
    unicode: Option<bool>,
    subpixel: Option<bool>,
) -> Outcome<SvgOptions> {
    let mut options = SvgOptions::default();
    if let Some(width) = width {
        options.width = pixels(width, "width")?;
    }
    if let Some(height) = height {
        options.height = pixels(height, "height")?;
    }
    if let Some(erase) = erase_under_text {
        options.erase_under_text = erase;
    }
    if let Some(equal) = equal_aspect {
        options.equal_aspect = equal;
    }
    if let Some(unicode) = unicode {
        options.unicode = unicode;
    }
    if let Some(subpixel) = subpixel {
        options.subpixel = subpixel;
    }
    Ok(options)
}

/// The options of a scene's projection, each the default where it is not
/// given: the page `page_width` by `page_height` pixels, `erase` and
/// `screen_aligned_text`.
pub fn project_options(
    page_width: Option<f64>,
    page_height: Option<f64>,
    erase: Option<bool>,
    screen_aligned_text: Option<bool>,
) -> Outcome<ProjectOptions> {
    let mut options = ProjectOptions::default();
    if let Some(width) = page_width {
        options.page_width = pixels(width, "pageWidth")?;
    }
    if let Some(height) = page_height {
        options.page_height = pixels(height, "pageHeight")?;
    }
    if let Some(erase) = erase {
        options.erase = erase;
    }
    if let Some(aligned) = screen_aligned_text {
        options.screen_aligned_text = aligned;
    }
    Ok(options)
}
