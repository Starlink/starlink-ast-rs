// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The JavaScript interface, through wasm-bindgen.

use std::cell::RefCell;

use wasm_bindgen::prelude::*;

use crate::{Kept, PlotRequest, PlotResult};

thread_local! {
    /// The 3-D scene of the last [`plot`], which [`project`] draws again.
    static LAST: RefCell<Kept> = RefCell::new(Kept::default());
}

/// The three outputs of [`plot`]: each output's text, or the messages that
/// say why it could not be made, whichever there is; the other is
/// `undefined`.
#[wasm_bindgen]
pub struct PlotOutput {
    result: PlotResult,
}

#[wasm_bindgen]
impl PlotOutput {
    /// The annotated grid as an SVG document.
    pub fn svg(&self) -> Option<String> {
        self.result.svg.clone().ok()
    }

    /// Why the grid could not be drawn, one message per line.
    pub fn svg_error(&self) -> Option<String> {
        self.result.svg.clone().err()
    }

    /// The header rewritten as FITS-WCS, one card per line.
    pub fn fits(&self) -> Option<String> {
        self.result.fits.clone().ok()
    }

    /// Why the FITS-WCS cards could not be written, one message per line.
    pub fn fits_error(&self) -> Option<String> {
        self.result.fits.clone().err()
    }

    /// The coordinate system as Native text.
    pub fn ast(&self) -> Option<String> {
        self.result.ast.clone().ok()
    }

    /// Why the Native text could not be written, one message per line.
    pub fn ast_error(&self) -> Option<String> {
        self.result.ast.clone().err()
    }

    /// Whether the grid is a 3-D one, which [`project`] can draw again from
    /// another viewpoint.
    pub fn is_3d(&self) -> bool {
        self.result.scene.is_some()
    }

    /// The viewpoint the grid of a 3-D plot was drawn from, as `[azimuth,
    /// elevation, zoom, perspective]`: the angles in degrees, a zoom of 1
    /// and perspective as 1 or 0; `undefined` for a 2-D plot.
    pub fn orbit(&self) -> Option<Box<[f64]>> {
        self.result
            .scene
            .as_ref()
            .map(|s| Box::from(crate::auto_orbit_params(s).as_slice()))
    }
}

/// Reads a FITS header and makes the plotter's three outputs.
///
/// `width` and `height` are numbers as JavaScript has them: one that is not
/// a whole number of pixels from 16 to 4096, NaN included, makes the grid an
/// error naming it.
/// `version` is the version character of the axes to plot, its first
/// character used: empty or a space for the primary axes, `$` for pixel
/// coordinates, or the letter of alternate axes. `page_look` draws on the
/// centred square PGPLOT would draw on, with text sized to it and minus
/// signs drawn as U+2212, as the page shows it.
#[wasm_bindgen]
pub fn plot(
    header: String,
    plot_settings: String,
    fitschan_settings: String,
    width: f64,
    height: f64,
    version: String,
    page_look: bool,
) -> PlotOutput {
    let request = PlotRequest {
        header,
        plot_settings,
        fitschan_settings,
        width,
        height,
        version: version.chars().next().unwrap_or(' '),
        page_look,
    };
    let result = crate::plot(&request);
    LAST.with(|last| last.borrow_mut().set(&result));
    PlotOutput { result }
}

/// The grid of [`project`]: the SVG document, or the messages that say why
/// it could not be drawn, whichever there is; the other is `undefined`.
#[wasm_bindgen]
pub struct ProjectOutput {
    result: Result<String, String>,
}

#[wasm_bindgen]
impl ProjectOutput {
    /// The grid as an SVG document.
    pub fn svg(&self) -> Option<String> {
        self.result.clone().ok()
    }

    /// Why the grid could not be drawn, one message per line.
    pub fn error(&self) -> Option<String> {
        self.result.clone().err()
    }
}

/// Draws the grid of the last [`plot`] again, from the orbit at `azimuth`
/// and `elevation` in degrees with the window scaled by `zoom`, perspective
/// or orthographic, on at most `width` by `height` pixels.
///
/// The elevation is clamped to -89 to 89 and `zoom` to 0.2 to 10. The last
/// plot must have been a 3-D one, or the result is an error saying no 3-D
/// scene has been plotted.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn project(
    azimuth: f64,
    elevation: f64,
    zoom: f64,
    perspective: bool,
    width: f64,
    height: f64,
    page_look: bool,
) -> ProjectOutput {
    let result = LAST.with(|last| {
        last.borrow().project(
            azimuth,
            elevation,
            zoom,
            perspective,
            width,
            height,
            page_look,
        )
    });
    ProjectOutput { result }
}

/// Panics, so that the page's smoke test can check it recovers from a trap.
#[cfg(feature = "smoke-test")]
#[wasm_bindgen]
pub fn __trap_for_test() {
    panic!("trap requested by the smoke test");
}
