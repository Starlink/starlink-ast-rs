// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! A window that draws the celestial coordinate grid of a FITS image, laid out
//! again whenever the window changes size.
//!
//! Run it with `cargo run --example grid`.

use eframe::egui::{self, CentralPanel, Rect, Shape};
use starlink_ast::error::AstResult;
use starlink_ast::frames::Frame;
use starlink_ast::plot::{Draw, Plot};
use starlink_ast::{AnyObject, Channel, FitsChan};
use starlink_ast_egui::EguiGrf;

const HEADER: &str = "\
CTYPE1  = 'RA---TAN'
CTYPE2  = 'DEC--TAN'
CRPIX1  =                500.5
CRPIX2  =                500.5
CRVAL1  =                150.1
CRVAL2  =                  2.2
CDELT1  =               -0.001
CDELT2  =                0.001
RADESYS = 'ICRS'
END";

/// The grid of the 1000 by 1000 image of [`HEADER`], filling `rect` but for a
/// margin that holds the labels.
fn grid(ui: &egui::Ui, rect: Rect) -> AstResult<Vec<Shape>> {
    let Some(AnyObject::FrameSet(wcs)) = FitsChan::from_header(HEADER)?.read()? else {
        return Ok(Vec::new());
    };
    let (margin, w, h) = (60.0, rect.width(), rect.height());
    let mut plot = Plot::new(
        &wcs,
        [margin, margin, w - margin, h - margin],
        [0.5, 0.5, 1000.5, 1000.5],
    )?;
    plot.set_title("A field in COSMOS")?;
    let visuals = ui.visuals();
    let mut grf = EguiGrf::new(ui.ctx(), rect, visuals.text_color(), visuals.panel_fill);
    plot.draw_grid(&mut grf)?;
    Ok(grf.into_shapes())
}

struct App;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        CentralPanel::default().show(ui, |ui| {
            // A program that repaints often keeps the shapes, and draws the
            // grid again only when the rectangle or the theme changes.
            match grid(ui, ui.available_rect_before_wrap()) {
                Ok(shapes) => {
                    ui.painter().extend(shapes);
                }
                Err(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, error.to_string());
                }
            }
        });
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "A coordinate grid",
        eframe::NativeOptions::default(),
        Box::new(|_| Ok(Box::new(App))),
    )
}
