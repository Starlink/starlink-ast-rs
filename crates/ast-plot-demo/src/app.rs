// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The demo's window: a case picker and an attribute field above the
//! case's grid, drawn to fill the rest of the window.

use eframe::egui::{self, CentralPanel, Color32, ComboBox, Rect, Shape, TextEdit, TopBottomPanel};
use starlink_ast::grf::{Orbit, ProjectOptions, Scene, Window, project_scene};
use starlink_ast::plot::Draw;

use crate::cases::{DemoCase, build_plot, cases, graphics_box, plot_box};
use crate::cases3d::{DemoCase3d, cases3d, record_scene};
use crate::grf::{EguiGrf, UnitGrf};

/// The smallest drawing rectangle, in points on each side, drawn in.
const MIN_SIDE: f32 = 100.0;
/// The height of the case menu's popup, in points: the 3-D group and most
/// of the 2-D cases without scrolling.
const COMBO_HEIGHT: f32 = 560.0;

/// The shapes of the grid of `case`, with the attributes `attr`, drawn to
/// fill `rect`, with color index 1 `foreground` and color index 0 `background`.
///
/// # Errors
///
/// A message for the user when `rect` is too small to draw in, or the case
/// cannot be built or drawn with these attributes.
pub fn draw_case(
    ctx: &egui::Context,
    rect: Rect,
    case: &DemoCase,
    attr: &str,
    foreground: Color32,
    background: Color32,
) -> Result<Vec<Shape>, String> {
    if rect.width() < MIN_SIDE || rect.height() < MIN_SIDE {
        return Err("The window is too small to draw in.".to_owned());
    }
    let gbox = graphics_box(rect.width(), rect.height(), plot_box(case));
    let mut grf = EguiGrf::new(ctx, rect, foreground, background);
    build_plot(case, attr, gbox)
        .and_then(|mut plot| plot.draw_grid(&mut grf))
        .map_err(|e| e.message().to_owned())?;
    Ok(grf.into_shapes())
}

/// The lower and upper corners of a 3-D case's graphics box.
pub fn gbox_corners(case: &DemoCase3d) -> ([f32; 3], [f32; 3]) {
    let b = case.gbox;
    ([b[0], b[1], b[2]], [b[3], b[4], b[5]])
}

/// The largest rectangle centered in `rect` with the aspect ratio of
/// `window`, so the window's screen units are as long across as up.
pub fn drawing_rect(rect: Rect, window: &Window) -> Rect {
    let aspect = ((window.x2() - window.x1()) / (window.y2() - window.y1())).abs();
    let size = if rect.width() > aspect * rect.height() {
        egui::vec2(aspect * rect.height(), rect.height())
    } else {
        egui::vec2(rect.width(), rect.width() / aspect)
    };
    Rect::from_center_size(rect.center(), size)
}

/// The shapes of `scene` seen from `orbit` about `center` through `window`,
/// drawn in the largest rectangle centered in `rect` with the window's
/// aspect ratio, with color index 1 `foreground` and color index 0
/// `background`.
///
/// The projector blanks the box under each text itself, as the camera sees
/// it, so the backend's own blanking is off.
///
/// # Errors
///
/// A message for the user when `rect` is too small to draw in, or the scene
/// cannot be projected from this orbit.
#[allow(clippy::too_many_arguments)]
pub fn draw_scene(
    ctx: &egui::Context,
    rect: Rect,
    scene: &Scene,
    orbit: Orbit,
    window: Window,
    center: [f32; 3],
    foreground: Color32,
    background: Color32,
) -> Result<Vec<Shape>, String> {
    if rect.width() < MIN_SIDE || rect.height() < MIN_SIDE {
        return Err("The window is too small to draw in.".to_owned());
    }
    let area = drawing_rect(rect, &window);
    let mut grf = EguiGrf::new(ctx, area, foreground, background);
    grf.set_erase_under_text(false);
    let mut unit = UnitGrf::new(&mut grf, area.width(), area.height());
    let mut options = ProjectOptions::default();
    options.page_width = area.width() as u32;
    options.page_height = area.height() as u32;
    options.erase = true;
    orbit
        .camera(center)
        .and_then(|camera| project_scene(scene, &camera, &window, &mut unit, &options))
        .map_err(|e| e.message().to_owned())?;
    Ok(grf.into_shapes())
}

/// What a 3-D case's scene was recorded for: a change to either records it
/// again.
#[derive(Debug, Clone, PartialEq)]
struct SceneKey {
    case: usize,
    attr: String,
}

/// A recorded scene with the auto camera's orbit and window for the case's
/// graphics box, and the box's center.
struct Recorded {
    scene: Scene,
    orbit: Orbit,
    window: Window,
    center: [f32; 3],
}

/// What a projection of a scene was made for: a change to any of it
/// projects again, without recording the scene again.
#[derive(Debug, PartialEq)]
struct ViewKey {
    scene_key: SceneKey,
    orbit: Orbit,
    window: Window,
    /// The drawing rectangle, rounded to whole points.
    rect: [i32; 4],
    /// The screen scale, since egui's text layout is only good for the
    /// scale it was made at.
    pixels_per_point: u32,
    foreground: Color32,
    background: Color32,
}

/// The last recorded scene and the last projection of it.
#[derive(Default)]
struct SceneCache {
    scene: Option<(SceneKey, Result<Recorded, String>)>,
    view: Option<(ViewKey, Result<Vec<Shape>, String>)>,
    /// How many scenes have been recorded.
    recordings: usize,
    /// How many projections have been made.
    projections: usize,
}

impl SceneCache {
    /// The shapes of 3-D case `case`, number `index` in the list, with the
    /// attributes `attr`, seen from the auto orbit and drawn to fill `rect`;
    /// recorded only when the case or attributes change and projected only
    /// when anything else does.
    #[allow(clippy::too_many_arguments)]
    fn shapes(
        &mut self,
        ctx: &egui::Context,
        rect: Rect,
        index: usize,
        case: &DemoCase3d,
        attr: &str,
        foreground: Color32,
        background: Color32,
    ) -> Result<&[Shape], String> {
        let scene_key = SceneKey {
            case: index,
            attr: attr.to_owned(),
        };
        if self.scene.as_ref().is_none_or(|(k, _)| *k != scene_key) {
            self.recordings += 1;
            let recorded = record_scene(case, attr).and_then(|scene| {
                let (lbnd, ubnd) = gbox_corners(case);
                let (orbit, window, center) =
                    Orbit::auto(lbnd, ubnd).map_err(|e| e.message().to_owned())?;
                Ok(Recorded {
                    scene,
                    orbit,
                    window,
                    center,
                })
            });
            self.scene = Some((scene_key.clone(), recorded));
        }
        let Some((_, recorded)) = &self.scene else {
            unreachable!("a scene was recorded above");
        };
        let recorded = recorded.as_ref().map_err(Clone::clone)?;
        let view_key = ViewKey {
            scene_key,
            orbit: recorded.orbit,
            window: recorded.window,
            rect: [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(|v| v.round() as i32),
            pixels_per_point: ctx.pixels_per_point().to_bits(),
            foreground,
            background,
        };
        if self.view.as_ref().is_none_or(|(k, _)| *k != view_key) {
            self.projections += 1;
            let shapes = draw_scene(
                ctx,
                rect,
                &recorded.scene,
                recorded.orbit,
                recorded.window,
                recorded.center,
                foreground,
                background,
            );
            self.view = Some((view_key, shapes));
        }
        match &self.view {
            Some((_, Ok(shapes))) => Ok(shapes),
            Some((_, Err(message))) => Err(message.clone()),
            None => unreachable!("a view was projected above"),
        }
    }
}

/// What a drawing was made for: a change to any of it draws again.
#[derive(Debug, PartialEq)]
struct DrawingKey {
    case: usize,
    attr: String,
    /// The drawing rectangle, rounded to whole points.
    rect: [i32; 4],
    /// The screen scale, since egui's text layout is only good for the
    /// scale it was made at.
    pixels_per_point: u32,
    foreground: Color32,
    background: Color32,
}

impl DrawingKey {
    fn new(
        case: usize,
        attr: &str,
        rect: Rect,
        pixels_per_point: f32,
        foreground: Color32,
        background: Color32,
    ) -> Self {
        Self {
            case,
            attr: attr.to_owned(),
            rect: [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(|v| v.round() as i32),
            pixels_per_point: pixels_per_point.to_bits(),
            foreground,
            background,
        }
    }
}

struct Drawing {
    key: DrawingKey,
    result: Result<Vec<Shape>, String>,
}

/// The demo application.
pub struct DemoApp {
    cases: Vec<DemoCase>,
    selected: usize,
    cases3d: Vec<DemoCase3d>,
    /// The selected 3-D case, drawn in place of the selected 2-D case.
    selected3d: Option<usize>,
    /// The attribute field's text, applied on Enter or when it loses focus.
    edit: String,
    /// The attributes the drawing uses.
    applied: String,
    drawing: Option<Drawing>,
    scenes: SceneCache,
}

impl Default for DemoApp {
    fn default() -> Self {
        Self::with_case(None)
    }
}

impl DemoApp {
    /// The demo with the built-in cases, after `first` if it is given, and
    /// the first case selected.
    pub fn with_case(first: Option<DemoCase>) -> Self {
        let cases: Vec<DemoCase> = first.into_iter().chain(cases()).collect();
        let attr = cases[0].attr.to_owned();
        Self {
            cases,
            selected: 0,
            cases3d: cases3d(),
            selected3d: None,
            edit: attr.clone(),
            applied: attr,
            drawing: None,
            scenes: SceneCache::default(),
        }
    }

    fn selected_name(&self) -> &'static str {
        match self.selected3d {
            Some(i) => self.cases3d[i].name,
            None => self.cases[self.selected].name,
        }
    }

    fn reset_attributes(&mut self) {
        self.edit = match self.selected3d {
            Some(i) => self.cases3d[i].attr,
            None => self.cases[self.selected].attr,
        }
        .to_owned();
        self.applied = self.edit.clone();
    }
}

impl eframe::App for DemoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        TopBottomPanel::top("controls").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let before = (self.selected, self.selected3d);
                // The 3-D group comes first and the popup is tall enough to
                // show it without scrolling past the twenty 2-D cases.
                ComboBox::from_label("Case")
                    .selected_text(self.selected_name())
                    .height(COMBO_HEIGHT)
                    .show_ui(ui, |ui| {
                        ui.label("3-D");
                        for (i, case) in self.cases3d.iter().enumerate() {
                            ui.selectable_value(&mut self.selected3d, Some(i), case.name);
                        }
                        ui.separator();
                        ui.label("2-D");
                        for (i, case) in self.cases.iter().enumerate() {
                            let on = self.selected3d.is_none() && self.selected == i;
                            if ui.selectable_label(on, case.name).clicked() {
                                (self.selected, self.selected3d) = (i, None);
                            }
                        }
                    });
                // The button is drawn on every frame, so the row keeps its
                // layout on the frame a new case is picked.
                let reset = ui.button("Reset").clicked();
                if (self.selected, self.selected3d) != before || reset {
                    self.reset_attributes();
                }
                ui.label("Attributes");
                let field = TextEdit::singleline(&mut self.edit)
                    .desired_width(f32::INFINITY)
                    .hint_text("Name=value, separated by commas");
                if ui.add(field).lost_focus() {
                    self.applied = self.edit.clone();
                }
            });
        });
        CentralPanel::default().show(ctx, |ui| {
            let rect = ui.available_rect_before_wrap();
            let visuals = ui.visuals();
            let (foreground, background) = (visuals.text_color(), visuals.panel_fill);
            if let Some(i) = self.selected3d {
                let case = &self.cases3d[i];
                match self
                    .scenes
                    .shapes(ctx, rect, i, case, &self.applied, foreground, background)
                {
                    Ok(shapes) => ui.painter().extend(shapes.iter().cloned()),
                    Err(message) => {
                        ui.colored_label(ui.visuals().error_fg_color, message);
                    }
                }
                return;
            }
            let key = DrawingKey::new(
                self.selected,
                &self.applied,
                rect,
                ctx.pixels_per_point(),
                foreground,
                background,
            );
            if self.drawing.as_ref().is_none_or(|d| d.key != key) {
                let case = &self.cases[self.selected];
                let result = draw_case(ctx, rect, case, &self.applied, foreground, background);
                self.drawing = Some(Drawing { key, result });
            }
            match self.drawing.as_ref().map(|d| &d.result) {
                Some(Ok(shapes)) => ui.painter().extend(shapes.iter().cloned()),
                Some(Err(message)) => {
                    ui.colored_label(ui.visuals().error_fg_color, message);
                }
                None => {}
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cases::cases;
    use crate::cases3d::{DemoCase3d, cases3d, record_scene};
    use eframe::egui::{self, Color32, Pos2, RawInput, Rect, Shape};
    use starlink_ast::grf::{Camera, Orbit};

    fn run<R>(f: impl FnOnce(&egui::Context) -> R) -> R {
        let ctx = egui::Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0))),
            ..Default::default()
        };
        let mut f = Some(f);
        let mut result = None;
        let _ = ctx.run(input, |ctx| result = Some((f.take().unwrap())(ctx)));
        result.unwrap()
    }

    fn draw(rect: Rect, attr: &str) -> Result<Vec<Shape>, String> {
        let case = cases()[0];
        run(|ctx| draw_case(ctx, rect, &case, attr, Color32::WHITE, Color32::BLACK))
    }

    #[test]
    fn draw_case_refuses_a_tiny_rectangle() {
        let too_small = Err("The window is too small to draw in.".to_owned());
        assert_eq!(
            draw(Rect::from_min_size(Pos2::ZERO, egui::Vec2::ZERO), ""),
            too_small
        );
        let narrow = Rect::from_min_size(Pos2::ZERO, egui::vec2(99.0, 500.0));
        assert_eq!(draw(narrow, ""), too_small);
    }

    #[test]
    fn draw_case_reports_a_bad_attribute() {
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let err = draw(rect, "nosuch=1").unwrap_err();
        assert!(err.contains("nosuch"), "{err}");
    }

    #[test]
    fn draw_case_survives_a_huge_text_size() {
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        for attr in ["size=inf", "size=1000", "Size(title)=300"] {
            assert!(draw(rect, attr).is_ok(), "{attr}");
        }
    }

    #[test]
    fn a_new_screen_scale_draws_again() {
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let key = |ppp| DrawingKey::new(0, "", rect, ppp, Color32::WHITE, Color32::BLACK);
        assert_eq!(key(1.0), key(1.0));
        assert_ne!(key(1.0), key(2.0));
    }

    #[test]
    fn a_command_line_case_comes_first_and_is_selected() {
        let mut mine = cases()[3];
        mine.name = "mine";
        mine.attr = "Grid=1";
        let app = DemoApp::with_case(Some(mine));
        assert_eq!(app.cases.len(), 21);
        assert_eq!(app.cases[0].name, "mine");
        assert_eq!(app.selected, 0);
        assert_eq!(
            (app.edit.as_str(), app.applied.as_str()),
            ("Grid=1", "Grid=1")
        );
    }

    #[test]
    fn draw_case_draws_a_grid() {
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let shapes = draw(rect, cases()[0].attr).unwrap();
        assert!(!shapes.is_empty());
    }

    fn test1() -> DemoCase3d {
        *cases3d().iter().find(|c| c.name == "test1").unwrap()
    }

    #[test]
    fn projecting_a_scene_gives_shapes() {
        let case = test1();
        let scene = record_scene(&case, case.attr).unwrap();
        let (lbnd, ubnd) = gbox_corners(&case);
        let (orbit, window, center) = Orbit::auto(lbnd, ubnd).unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0));
        let shapes = run(|ctx| {
            draw_scene(
                ctx,
                rect,
                &scene,
                orbit,
                window,
                center,
                Color32::WHITE,
                Color32::BLACK,
            )
        })
        .unwrap();
        assert!(!shapes.is_empty());
    }

    #[test]
    fn the_picture_keeps_the_windows_aspect() {
        // An orthographic camera looking down on a 2 by 1 rectangle fits a
        // window of aspect 2:1.
        let camera = Camera::new([0.0, 0.0, 10.0], [0.0; 3], [0.0, 1.0, 0.0], 0.0).unwrap();
        let window = Window::fit(&camera, [-1.0, -0.5, 0.0], [1.0, 0.5, 0.0]).unwrap();
        let aspect = (window.x2() - window.x1()) / (window.y2() - window.y1());
        assert!((aspect - 2.0).abs() < 1e-5, "{aspect}");
        let rect = Rect::from_min_size(Pos2::new(10.0, 20.0), egui::vec2(400.0, 400.0));
        let area = drawing_rect(rect, &window);
        assert!((area.width() - 400.0).abs() < 1e-3, "{area:?}");
        assert!((area.height() - 200.0).abs() < 1e-3, "{area:?}");
        assert!((area.min.x - 10.0).abs() < 1e-3, "{area:?}");
        assert!((area.min.y - 120.0).abs() < 1e-3, "{area:?}");
        // A short, wide rect narrows the picture instead.
        let wide = Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 100.0));
        let area = drawing_rect(wide, &window);
        assert!((area.width() - 200.0).abs() < 1e-3, "{area:?}");
        assert!((area.min.x - 100.0).abs() < 1e-3, "{area:?}");
    }

    #[test]
    fn resize_reprojects_without_rerecording() {
        let case = test1();
        let mut cache = SceneCache::default();
        for size in [egui::vec2(600.0, 400.0), egui::vec2(800.0, 500.0)] {
            let rect = Rect::from_min_size(Pos2::ZERO, size);
            let ok = run(|ctx| {
                cache
                    .shapes(
                        ctx,
                        rect,
                        0,
                        &case,
                        case.attr,
                        Color32::WHITE,
                        Color32::BLACK,
                    )
                    .is_ok()
            });
            assert!(ok);
        }
        assert_eq!((cache.recordings, cache.projections), (1, 2));
    }
}
