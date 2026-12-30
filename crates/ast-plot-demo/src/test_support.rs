// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Helpers shared by the crate's unit tests.

use eframe::egui::{self, Pos2, RawInput, Rect};

/// The result of `f` run inside one frame of a fresh egui context on an 800
/// by 600 screen.
pub fn run<R>(f: impl FnOnce(&egui::Context) -> R) -> R {
    let ctx = egui::Context::default();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0))),
        ..Default::default()
    };
    let mut f = Some(f);
    let mut result = None;
    let output = ctx.run_ui(input, |ui| result = Some((f.take().unwrap())(ui.ctx())));
    output.drop_without_applying_deltas();
    result.unwrap()
}
