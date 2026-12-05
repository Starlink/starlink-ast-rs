// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The demo's window: a case picker and an attribute field above the
//! case's grid, drawn to fill the rest of the window.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use eframe::egui::{
    self, CentralPanel, Color32, ComboBox, Rect, Shape, Stroke, TextEdit, TopBottomPanel,
};
use starlink_ast::error::AstResult;
use starlink_ast::grf::{Orbit, ProjectOptions, Scene, Window, legible_scale, project_scene};
use starlink_ast::plot::{Draw, Plot};
use starlink_ast::regions::Region;

use crate::cases::{DemoCase, build_plot, cases, graphics_box, plot_box};
use crate::cases_stcs::{SkyDocument, StcsCase, read_sky_document, stcs_cases};
use crate::cases3d::{DemoCase3d, cases3d, record_scene};
use crate::grf::{EguiGrf, UnitGrf};
use crate::moc_layer::{
    MocBuild, build_moc, cell_polygons, cell_shapes, differences, draw_skipped_outlines,
    empty_reason, read_cds_moc,
};
use crate::sky_plot::{SKY_PLOT_BOX, build_sky_plot, draw_document};

/// The smallest drawing rectangle, in points on each side, drawn in.
const MIN_SIDE: f32 = 100.0;
/// The largest height of the case menu's popup, in points: the 3-D and STC-S
/// groups without scrolling on a screen tall enough, the popup being no
/// taller than the screen allows.
const COMBO_HEIGHT: f32 = 1040.0;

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
/// With `flat_text` each text is drawn screen-aligned, at the size it would
/// have facing the camera at its depth whichever way its face is turned, and
/// the backend blanks under it; otherwise it is drawn in its face's plane as the C library's
/// SVG draws it, with the projector blanking the box under it as the camera
/// sees it and the backend's own blanking off.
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
    flat_text: bool,
) -> Result<Vec<Shape>, String> {
    if rect.width() < MIN_SIDE || rect.height() < MIN_SIDE {
        return Err("The window is too small to draw in.".to_owned());
    }
    let area = drawing_rect(rect, &window);
    let mut grf = EguiGrf::new(ctx, area, foreground, background);
    grf.set_erase_under_text(flat_text);
    let mut unit = UnitGrf::new(&mut grf, area.width(), area.height());
    let mut options = ProjectOptions::default();
    options.page_width = area.width() as u32;
    options.page_height = area.height() as u32;
    options.erase = !flat_text;
    options.screen_aligned_text = flat_text;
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

/// Degrees of azimuth or elevation per pixel of mouse drag.
const DEGREES_PER_PIXEL: f32 = 0.5;
/// Points of scroll per 1.1-fold zoom step.
const POINTS_PER_ZOOM_STEP: f32 = 50.0;
/// The smallest and largest window, as multiples of the auto window.
const ZOOM_RANGE: (f32, f32) = (0.2, 10.0);

/// `orbit` after the mouse is dragged by `delta` points: dragging right turns
/// the azimuth back and dragging down raises the elevation.
fn orbit_after_drag(orbit: Orbit, delta: egui::Vec2) -> Orbit {
    orbit
        .with_azimuth(orbit.azimuth() - DEGREES_PER_PIXEL * delta.x)
        .with_elevation(orbit.elevation() + DEGREES_PER_PIXEL * delta.y)
}

/// The window's scale relative to the auto window after `scroll` points of
/// wheel from the scale `zoom` (positive scroll zooms in).
///
/// Each 50 points shrinks the window 1.1-fold about its center, and the
/// scale stays within `ZOOM_RANGE`.
/// Perspective and orthographic views zoom alike: the eye never moves, so
/// the strength of the perspective is the same at every zoom.
fn zoom(zoom: f32, scroll: f32) -> f32 {
    (zoom * 1.1f32.powf(-scroll / POINTS_PER_ZOOM_STEP)).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1)
}

/// The auto view: the orbit a scene was recorded with, at the auto window.
fn reset(auto: &(Orbit, Window)) -> (Orbit, f32) {
    (auto.0, 1.0)
}

/// A recorded scene with the auto camera's orbit and window for the case's
/// graphics box, the box's center, and the view being shown.
///
/// The view's orbit keeps the auto distance; zooming scales the window, by
/// `zoom` relative to the auto window, the same way in either projection.
struct Recorded {
    scene: Scene,
    auto: (Orbit, Window),
    orbit: Orbit,
    zoom: f32,
    center: [f32; 3],
}

impl Recorded {
    /// The window the view is seen through: the auto window scaled by the
    /// zoom.
    fn window(&self) -> Window {
        self.auto.1.scaled(self.zoom)
    }

    /// Zoom by `scroll` points of wheel (positive zooms in).
    fn scroll(&mut self, scroll: f32) {
        self.zoom = zoom(self.zoom, scroll);
    }

    /// Switch between a perspective and an orthographic view, keeping the
    /// orbit's angles and distance and the zoom.
    fn set_perspective(&mut self, perspective: bool) {
        self.orbit = self.orbit.with_perspective(perspective);
    }

    /// Return to the auto view.
    fn reset(&mut self) {
        (self.orbit, self.zoom) = reset(&self.auto);
    }
}

/// What a projection of a scene was made for: a change to any of it
/// projects again, without recording the scene again.
#[derive(Debug, PartialEq)]
struct ViewKey {
    scene_key: SceneKey,
    orbit: Orbit,
    zoom: f32,
    /// The drawing rectangle, rounded to whole points.
    rect: [i32; 4],
    /// The screen scale, since egui's text layout is only good for the
    /// scale it was made at.
    pixels_per_point: u32,
    foreground: Color32,
    background: Color32,
    flat_text: bool,
}

/// The last recorded scene and the last projection of it.
struct SceneCache {
    scene: Option<(SceneKey, Result<Recorded, String>)>,
    view: Option<(ViewKey, Result<Vec<Shape>, String>)>,
    /// Whether text is drawn screen-aligned (see [`draw_scene`]), for every
    /// case; on by default.
    flat_text: bool,
    /// How many scenes have been recorded.
    recordings: usize,
    /// How many projections have been made.
    projections: usize,
}

impl Default for SceneCache {
    fn default() -> Self {
        Self {
            scene: None,
            view: None,
            flat_text: true,
            recordings: 0,
            projections: 0,
        }
    }
}

impl SceneCache {
    /// Record 3-D case `case`, number `index` in the list, with the
    /// attributes `attr`, unless that is the scene already held; the view
    /// starts at the auto orbit.
    /// A case that gives no scale is recorded at the legible scale of the
    /// auto orbit's window, so its text is legible and fits its layout.
    fn record(&mut self, index: usize, case: &DemoCase3d, attr: &str) {
        let scene_key = SceneKey {
            case: index,
            attr: attr.to_owned(),
        };
        if self.scene.as_ref().is_none_or(|(k, _)| *k != scene_key) {
            self.recordings += 1;
            let (lbnd, ubnd) = gbox_corners(case);
            let recorded = Orbit::auto(lbnd, ubnd)
                .map_err(|e| e.message().to_owned())
                .and_then(|(orbit, window, center)| {
                    let scene = record_scene(case, attr, legible_scale(&window))?;
                    Ok(Recorded {
                        scene,
                        auto: (orbit, window),
                        orbit,
                        zoom: 1.0,
                        center,
                    })
                });
            self.scene = Some((scene_key, recorded));
        }
    }

    /// The recorded scene's view, if the scene recorded.
    fn recorded_mut(&mut self) -> Option<&mut Recorded> {
        match &mut self.scene {
            Some((_, Ok(recorded))) => Some(recorded),
            _ => None,
        }
    }

    /// The shapes of the recorded scene, seen from its current view and
    /// drawn to fill `rect`; projected only when the view, the rectangle,
    /// the colors or the text mode change.
    fn shapes(
        &mut self,
        ctx: &egui::Context,
        rect: Rect,
        foreground: Color32,
        background: Color32,
    ) -> Result<&[Shape], String> {
        let Some((scene_key, recorded)) = &self.scene else {
            return Err("no scene has been recorded".to_owned());
        };
        let recorded = recorded.as_ref().map_err(Clone::clone)?;
        let view_key = ViewKey {
            scene_key: scene_key.clone(),
            orbit: recorded.orbit,
            zoom: recorded.zoom,
            rect: [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(|v| v.round() as i32),
            pixels_per_point: ctx.pixels_per_point().to_bits(),
            foreground,
            background,
            flat_text: self.flat_text,
        };
        if self.view.as_ref().is_none_or(|(k, _)| *k != view_key) {
            self.projections += 1;
            let shapes = draw_scene(
                ctx,
                rect,
                &recorded.scene,
                recorded.orbit,
                recorded.window(),
                recorded.center,
                foreground,
                background,
                self.flat_text,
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

/// What the MOC controls ask for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MocSettings {
    /// Whether the AST MOC layer is drawn.
    pub on: bool,
    /// The Moc's MaxOrder.
    pub order: i32,
    /// Whether MinOrder is set to MaxOrder, so the search tests cells down to
    /// the requested order and a region smaller than a cell at the default
    /// MinOrder is not missed.
    pub min_equals_max: bool,
    /// Whether the CDS MOC layer is drawn, when [`cds_available`].
    pub cds: bool,
}

impl Default for MocSettings {
    fn default() -> Self {
        Self {
            on: false,
            order: 8,
            min_equals_max: true,
            cds: false,
        }
    }
}

/// Whether the CDS overlay can be drawn: the case has a `.moc` and the order is its order.
pub fn cds_available(case: &StcsCase, order: i32) -> bool {
    case.cds_moc.is_some() && case.moc_order == Some(order)
}

/// Mocs built so far, by (case index, order, MinOrder flag), with a count of builds for the tests.
#[derive(Default)]
pub struct MocCache {
    mocs: HashMap<(usize, i32, bool), Rc<MocBuild>>,
    builds: usize,
}

impl MocCache {
    /// The Moc of `region` for `key`, `(case index, order, MinOrder = MaxOrder)`,
    /// built the first time the key is asked for.
    ///
    /// # Errors
    ///
    /// Any error building the Moc; a failed build is not kept.
    pub fn get_or_build(
        &mut self,
        key: (usize, i32, bool),
        region: &dyn Region,
    ) -> AstResult<Rc<MocBuild>> {
        if let Some(build) = self.mocs.get(&key) {
            return Ok(Rc::clone(build));
        }
        let build = Rc::new(build_moc(region, key.1, key.2)?);
        self.builds += 1;
        self.mocs.insert(key, Rc::clone(&build));
        Ok(build)
    }

    /// How many Mocs have been built.
    pub fn builds(&self) -> usize {
        self.builds
    }
}

/// The cell counts the status line shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StatusCounts {
    /// The cells of the AST Moc.
    pub cells: usize,
    /// The cells whose fill is drawn.
    pub filled: usize,
    /// The cells whose fill is skipped.
    pub skipped: usize,
    /// The cells only in the AST Moc, when the CDS layer is compared.
    pub ast_only: Option<usize>,
    /// The cells only in the CDS Moc, when the CDS layer is compared.
    pub cds_only: Option<usize>,
}

/// The status line's text.
///
/// The AST-only and CDS-only counts are given only when both are, and
/// `reason`, why the Moc is empty, goes last.
pub fn status_text(
    order: i32,
    counts: &StatusCounts,
    elapsed: Duration,
    reason: Option<&str>,
) -> String {
    let StatusCounts {
        cells,
        filled,
        skipped,
        ast_only,
        cds_only,
    } = *counts;
    let mut text = format!("Order {order}: {cells} cells, {filled} filled, {skipped} not filled");
    if let (Some(ast), Some(cds)) = (ast_only, cds_only) {
        text.push_str(&format!("; AST only {ast}, CDS only {cds}"));
    }
    text.push_str(&format!("; add_region {:.3} s", elapsed.as_secs_f64()));
    if let Some(reason) = reason {
        text.push_str("; ");
        text.push_str(reason);
    }
    text
}

/// The fill of the AST MOC layer's cells: PGPLOT color 3's hue, translucent
/// enough that the grid and the outline show through.
const AST_FILL: Color32 = Color32::from_rgba_premultiplied(0, 60, 0, 60);
/// The outline of the AST MOC layer's cells, and of its cells the CDS MOC lacks.
const AST_LINE: Color32 = Color32::from_rgb(0x00, 0xFF, 0x00);
/// The fill of the CDS MOC layer's cells: PGPLOT color 6's hue (magenta),
/// so that a cell in both layers reads as a mixed color.
const CDS_FILL: Color32 = Color32::from_rgba_premultiplied(60, 0, 60, 60);
/// The outline of the CDS MOC layer's cells, and of its cells the AST MOC lacks.
const CDS_LINE: Color32 = Color32::from_rgb(0xFF, 0x00, 0xFF);
/// The width of a cell's outline, in points.
const CELL_LINE_WIDTH: f32 = 0.5;
/// The width of the outline of a cell in only one of the two Mocs, in points.
const DIFFERENCE_LINE_WIDTH: f32 = 2.5;

/// The picture of an STC-S case and what the status area shows under it.
pub struct StcsDrawing {
    /// The grid, the Region and the MOC layers, in drawing order.
    pub shapes: Vec<Shape>,
    /// The counts of the AST MOC layer, or empty when it is off or refused.
    pub status: String,
    /// The error of each layer the library refused, as `"<layer>: <message>"`.
    pub errors: Vec<String>,
}

/// What the AST MOC layer gives the status line and the CDS layer.
struct AstLayer {
    build: Rc<MocBuild>,
    cells: usize,
    filled: usize,
    reason: Option<&'static str>,
}

/// The AST MOC layer: its shapes, and what the status line and the CDS
/// layer need.
///
/// Everything that can fail is computed before anything is drawn, and the
/// drawing goes into the layer's own `grf`, so a refused layer leaves
/// nothing behind.
fn ast_moc_layer(
    plot: &mut Plot,
    mut grf: EguiGrf,
    region: &dyn Region,
    settings: MocSettings,
    cache: &mut MocCache,
    case_index: usize,
) -> AstResult<(Vec<Shape>, AstLayer)> {
    let order = settings.order;
    let build = cache.get_or_build((case_index, order, settings.min_equals_max), region)?;
    let polygons = cell_polygons(plot, &build.moc, order)?;
    let reason = empty_reason(region, &build.moc)?;
    draw_skipped_outlines(plot, &mut grf, &polygons)?;
    let stroke = Stroke::new(CELL_LINE_WIDTH, AST_LINE);
    let cells = cell_shapes(&polygons, &|x, y| grf.to_screen(x, y), AST_FILL, stroke);
    let mut shapes = grf.into_shapes();
    shapes.extend(cells);
    let filled = polygons.iter().filter(|c| c.graphics.is_some()).count();
    let layer = AstLayer {
        build,
        cells: polygons.len(),
        filled,
        reason,
    };
    Ok((shapes, layer))
}

/// The numbers of cells only in the AST Moc and only in the CDS Moc.
type DifferenceCounts = (usize, usize);

/// The CDS MOC layer read from `text`, with the cells in only one of it and
/// `ast`'s Moc outlined more heavily: its shapes, and the counts of cells
/// only in the AST Moc and only in the CDS Moc when `ast` is given.
///
/// Everything that can fail is computed before anything is drawn, and the
/// drawing goes into the layer's own `grf`, so a refused layer leaves
/// nothing behind.
fn cds_moc_layer(
    plot: &mut Plot,
    mut grf: EguiGrf,
    text: &str,
    order: i32,
    ast: Option<&AstLayer>,
) -> AstResult<(Vec<Shape>, Option<DifferenceCounts>)> {
    let cds = read_cds_moc(text)?;
    let polygons = cell_polygons(plot, &cds, order)?;
    let mut only = Vec::new();
    let mut counts = None;
    if let Some(ast) = ast {
        let (ast_only, cds_only) = differences(&ast.build.moc, &cds)?;
        only.push((cell_polygons(plot, &ast_only, order)?, AST_LINE));
        only.push((cell_polygons(plot, &cds_only, order)?, CDS_LINE));
        counts = Some((ast_only.moc_length()?, cds_only.moc_length()?));
    }
    draw_skipped_outlines(plot, &mut grf, &polygons)?;
    let to_screen = |x, y| grf.to_screen(x, y);
    let stroke = Stroke::new(CELL_LINE_WIDTH, CDS_LINE);
    let mut cells = cell_shapes(&polygons, &to_screen, CDS_FILL, stroke);
    for (polygons, line) in &only {
        let stroke = Stroke::new(DIFFERENCE_LINE_WIDTH, *line);
        let outlines = cell_shapes(polygons, &to_screen, Color32::TRANSPARENT, stroke);
        cells.extend(
            outlines
                .into_iter()
                .filter(|s| !matches!(s, Shape::Mesh(_))),
        );
    }
    let mut shapes = grf.into_shapes();
    shapes.extend(cells);
    Ok((shapes, counts))
}

/// What one STC-S case is drawn from.
pub struct StcsCaseDraw<'a> {
    /// The case.
    pub case: &'a StcsCase,
    /// The case's document, read.
    pub doc: &'a SkyDocument,
    /// The Plot attributes.
    pub attr: &'a str,
    /// The MOC layers asked for.
    pub settings: MocSettings,
    /// The case's index in the list, under which its Mocs are cached.
    pub case_index: usize,
    /// The color of color index 1.
    pub foreground: Color32,
    /// The color of color index 0.
    pub background: Color32,
}

/// The STC-S case `input.case`, read to `input.doc`, drawn to fill `rect`
/// with the attributes `input.attr` and the MOC layers `input.settings` ask
/// for, with color index 1 `input.foreground` and color index 0
/// `input.background`.
///
/// The grid is drawn first, then the Region's outline (or its points), then
/// the AST MOC layer, built through `cache` under `input.case_index`, and, when
/// [`cds_available`], the CDS MOC layer with the cells in only one of the two
/// Mocs outlined more heavily.
/// A layer the library refuses is left out of the picture entirely and its
/// error listed in [`StcsDrawing::errors`], and the next layer is still drawn.
///
/// # Errors
///
/// A message for the user when `rect` is too small to draw in, or the grid
/// cannot be built or drawn with these attributes.
pub fn draw_stcs_case(
    ctx: &egui::Context,
    rect: Rect,
    input: &StcsCaseDraw<'_>,
    cache: &mut MocCache,
) -> Result<StcsDrawing, String> {
    let StcsCaseDraw {
        case,
        doc,
        attr,
        settings,
        case_index,
        foreground,
        background,
    } = *input;
    if rect.width() < MIN_SIDE || rect.height() < MIN_SIDE {
        return Err("The window is too small to draw in.".to_owned());
    }
    let gbox = graphics_box(rect.width(), rect.height(), SKY_PLOT_BOX);
    // Each layer draws into its own Grf, whose shapes are kept only when the
    // whole layer succeeds.
    let new_grf = || EguiGrf::new(ctx, rect, foreground, background);
    let mut grf = new_grf();
    let mut plot = build_sky_plot(doc, case.name, attr, gbox)
        .and_then(|mut plot| plot.draw_grid(&mut grf).map(|()| plot))
        .map_err(|e| e.message().to_owned())?;
    let mut shapes = grf.into_shapes();
    let mut errors = Vec::new();
    let mut outline = new_grf();
    match draw_document(&mut plot, &mut outline, doc) {
        Ok(()) => shapes.extend(outline.into_shapes()),
        Err(e) => errors.push(format!("outline: {}", e.message())),
    }
    let region = doc.region.as_ref();
    let mut ast = None;
    let mut counts = None;
    if settings.on {
        match ast_moc_layer(&mut plot, new_grf(), region, settings, cache, case_index) {
            Ok((layer_shapes, layer)) => {
                shapes.extend(layer_shapes);
                ast = Some(layer);
            }
            Err(e) => errors.push(format!("AST MOC: {}", e.message())),
        }
    }
    if settings.cds
        && cds_available(case, settings.order)
        && let Some(text) = case.cds_moc
    {
        match cds_moc_layer(&mut plot, new_grf(), text, settings.order, ast.as_ref()) {
            Ok((layer_shapes, differences)) => {
                shapes.extend(layer_shapes);
                counts = differences;
            }
            Err(e) => errors.push(format!("CDS MOC: {}", e.message())),
        }
    }
    let status = ast.map_or_else(String::new, |ast| {
        let status_counts = StatusCounts {
            cells: ast.cells,
            filled: ast.filled,
            skipped: ast.cells - ast.filled,
            ast_only: counts.map(|c| c.0),
            cds_only: counts.map(|c| c.1),
        };
        status_text(
            settings.order,
            &status_counts,
            ast.build.elapsed,
            ast.reason,
        )
    });
    Ok(StcsDrawing {
        shapes,
        status,
        errors,
    })
}

/// What an STC-S drawing was made for: a change to any of it draws again.
#[derive(Debug, PartialEq)]
struct StcsDrawingKey {
    drawing: DrawingKey,
    moc: MocSettings,
}

struct CachedStcsDrawing {
    key: StcsDrawingKey,
    result: Result<StcsDrawing, String>,
}

/// What reading an STC-S case's document gave: the document, `None` when it
/// has no sky region, or the reader's message.
type DocumentRead = Result<Option<Rc<SkyDocument>>, String>;

/// The document of STC-S case `name` from what reading it gave, or the text
/// shown in its place: the reader's message when the read failed, or that the
/// case has no sky region.
fn read_document<'a>(name: &str, read: &'a DocumentRead) -> Result<&'a SkyDocument, String> {
    match read {
        Ok(Some(doc)) => Ok(doc),
        Ok(None) => Err(format!("{name} has no sky region")),
        Err(message) => Err(message.clone()),
    }
}

/// The demo application.
pub struct DemoApp {
    cases: Vec<DemoCase>,
    selected: usize,
    cases3d: Vec<DemoCase3d>,
    /// The selected 3-D case, drawn in place of the selected 2-D case.
    selected3d: Option<usize>,
    stcs: Vec<StcsCase>,
    /// The selected STC-S case, drawn in place of the selected 2-D case;
    /// at most one of it and `selected3d` is set.
    selected_stcs: Option<usize>,
    /// The selected STC-S case's index and what reading its document gave,
    /// read when it is selected.
    stcs_doc: Option<(usize, DocumentRead)>,
    /// The error of the last "Copy MOC" or "Copy JSON", until a copy succeeds
    /// or the selection changes.
    copy_error: Option<String>,
    /// What the MOC controls ask for.
    moc: MocSettings,
    /// The order slider's value, copied into `moc` when it is not being dragged.
    order_edit: i32,
    moc_cache: MocCache,
    /// The attribute field's text, applied on Enter or when it loses focus.
    edit: String,
    /// The attributes the drawing uses.
    applied: String,
    drawing: Option<Drawing>,
    stcs_drawing: Option<CachedStcsDrawing>,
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
            stcs: stcs_cases(),
            selected_stcs: None,
            stcs_doc: None,
            copy_error: None,
            moc: MocSettings::default(),
            order_edit: MocSettings::default().order,
            moc_cache: MocCache::default(),
            edit: attr.clone(),
            applied: attr,
            drawing: None,
            stcs_drawing: None,
            scenes: SceneCache::default(),
        }
    }

    fn selected_name(&self) -> &'static str {
        match (self.selected3d, self.selected_stcs) {
            (Some(i), _) => self.cases3d[i].name,
            (None, Some(i)) => self.stcs[i].name,
            (None, None) => self.cases[self.selected].name,
        }
    }

    fn reset_attributes(&mut self) {
        self.edit = match (self.selected3d, self.selected_stcs) {
            (Some(i), _) => self.cases3d[i].attr,
            // An STC-S case has no attributes of its own.
            (None, Some(_)) => "",
            (None, None) => self.cases[self.selected].attr,
        }
        .to_owned();
        self.applied = self.edit.clone();
    }

    /// Select STC-S case `index`, read its document and reset the attributes.
    pub fn select_stcs(&mut self, index: usize) {
        self.selected_stcs = Some(index);
        self.selected3d = None;
        if self.stcs_doc.as_ref().is_none_or(|(i, _)| *i != index) {
            let read = read_sky_document(self.stcs[index].text)
                .map(|doc| doc.map(Rc::new))
                .map_err(|e| e.message().to_owned());
            self.stcs_doc = Some((index, read));
        }
        self.reset_attributes();
    }

    /// The MOC controls of the top bar, for STC-S case `index`.
    fn moc_controls(&mut self, ui: &mut egui::Ui, index: usize) {
        let case = self.stcs[index];
        ui.checkbox(&mut self.moc.on, "MOC");
        let slider = egui::Slider::new(&mut self.order_edit, 3..=12)
            .integer()
            .text("Order");
        // The Moc is built again only when the slider is let go, not at
        // every order a drag passes through.
        if !ui.add(slider).dragged() {
            self.moc.order = self.order_edit;
        }
        ui.checkbox(&mut self.moc.min_equals_max, "MinOrder = MaxOrder");
        let why = match case.moc_order {
            Some(n) if case.cds_moc.is_some() => format!("The corpus MOC is at order {n}"),
            _ => "The corpus has no MOC for this document".to_owned(),
        };
        let available = cds_available(&case, self.moc.order);
        if !available {
            self.moc.cds = false;
        }
        ui.add_enabled(available, egui::Checkbox::new(&mut self.moc.cds, "CDS MOC"))
            .on_disabled_hover_text(why);
        let key = (index, self.moc.order, self.moc.min_equals_max);
        for (label, json) in [("Copy MOC", false), ("Copy JSON", true)] {
            if ui
                .add_enabled(self.moc.on, egui::Button::new(label))
                .clicked()
                && let Some((_, Ok(Some(doc)))) = &self.stcs_doc
            {
                let copied = self
                    .moc_cache
                    .get_or_build(key, doc.region.as_ref())
                    .and_then(|build| build.moc.get_moc_string(json));
                match copied {
                    Ok(text) => {
                        ui.ctx().copy_text(text);
                        self.copy_error = None;
                    }
                    Err(e) => self.copy_error = Some(format!("{label}: {}", e.message())),
                }
            }
        }
    }

    /// The side panel of STC-S case `index`: its text and the reader's warnings.
    fn stcs_panel(&self, ctx: &egui::Context, index: usize) {
        let case = self.stcs[index];
        egui::SidePanel::right("stcs").show(ctx, |ui| {
            ui.heading(case.name);
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut text = case.text;
                ui.add(
                    TextEdit::multiline(&mut text)
                        .code_editor()
                        .interactive(false)
                        .desired_width(f32::INFINITY),
                );
                if let Some((_, Ok(Some(doc)))) = &self.stcs_doc
                    && !doc.warnings.is_empty()
                {
                    ui.label("Warnings");
                    for warning in &doc.warnings {
                        ui.label(format!("\u{2022} {warning}"));
                    }
                }
            });
        });
    }

    /// The STC-S drawing for `rect`, drawn again when its key changes.
    fn stcs_drawing(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        rect: Rect,
        foreground: Color32,
        background: Color32,
    ) -> &Result<StcsDrawing, String> {
        let key = StcsDrawingKey {
            drawing: DrawingKey::new(
                index,
                &self.applied,
                rect,
                ctx.pixels_per_point(),
                foreground,
                background,
            ),
            moc: self.moc,
        };
        if self.stcs_drawing.as_ref().is_none_or(|d| d.key != key) {
            let result = match &self.stcs_doc {
                Some((i, read)) if *i == index => read_document(self.stcs[index].name, read)
                    .and_then(|doc| {
                        let input = StcsCaseDraw {
                            case: &self.stcs[index],
                            doc,
                            attr: &self.applied,
                            settings: self.moc,
                            case_index: index,
                            foreground,
                            background,
                        };
                        draw_stcs_case(ctx, rect, &input, &mut self.moc_cache)
                    }),
                _ => Err(format!("{} has no sky region", self.stcs[index].name)),
            };
            self.stcs_drawing = Some(CachedStcsDrawing { key, result });
            // The status panel was laid out before the picture was drawn, so
            // the pass is run again to show this drawing's status, and a
            // frame is asked for in case this pass is the last one egui runs.
            ctx.request_discard("the STC-S drawing changed");
            ctx.request_repaint();
        }
        &self.stcs_drawing.as_ref().expect("drawn above").result
    }
}

impl eframe::App for DemoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        TopBottomPanel::top("controls").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let before = (self.selected, self.selected3d, self.selected_stcs);
                // The 3-D group comes first, then the STC-S group, and the
                // popup is tall enough to show both without scrolling.
                let mut picked_stcs = None;
                ComboBox::from_label("Case")
                    .selected_text(self.selected_name())
                    .height(COMBO_HEIGHT)
                    .show_ui(ui, |ui| {
                        ui.label("3-D");
                        for (i, case) in self.cases3d.iter().enumerate() {
                            if ui
                                .selectable_label(self.selected3d == Some(i), case.name)
                                .clicked()
                            {
                                (self.selected3d, self.selected_stcs) = (Some(i), None);
                            }
                        }
                        ui.separator();
                        ui.label("STC-S");
                        for (i, case) in self.stcs.iter().enumerate() {
                            let on = self.selected_stcs == Some(i);
                            if ui.selectable_label(on, case.name).clicked() {
                                picked_stcs = Some(i);
                            }
                        }
                        ui.separator();
                        ui.label("2-D");
                        for (i, case) in self.cases.iter().enumerate() {
                            let on = self.selected3d.is_none()
                                && self.selected_stcs.is_none()
                                && self.selected == i;
                            if ui.selectable_label(on, case.name).clicked() {
                                (self.selected, self.selected3d, self.selected_stcs) =
                                    (i, None, None);
                            }
                        }
                    });
                if let Some(i) = picked_stcs {
                    self.select_stcs(i);
                }
                // The button is drawn on every frame, so the row keeps its
                // layout on the frame a new case is picked.
                let reset = ui.button("Reset").clicked();
                let changed = (self.selected, self.selected3d, self.selected_stcs) != before;
                if changed {
                    self.copy_error = None;
                }
                if changed || reset {
                    self.reset_attributes();
                }
                if let Some(i) = self.selected_stcs {
                    self.moc_controls(ui, i);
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
        // At most one of `selected3d` and `selected_stcs` is set.
        let stcs = self.selected_stcs;
        if let Some(i) = stcs {
            // The status of the drawing last made: the drawing is made in the
            // central panel, which egui lays out after this one.
            TopBottomPanel::bottom("status").show(ctx, |ui| {
                if let Some(Ok(drawing)) = self.stcs_drawing.as_ref().map(|d| &d.result) {
                    if !drawing.status.is_empty() {
                        ui.label(&drawing.status);
                    }
                    for error in &drawing.errors {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                }
                if let Some(error) = &self.copy_error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
            });
            self.stcs_panel(ctx, i);
        }
        CentralPanel::default().show(ctx, |ui| {
            let rect = ui.available_rect_before_wrap();
            let visuals = ui.visuals();
            let (foreground, background) = (visuals.text_color(), visuals.panel_fill);
            if let Some(i) = self.selected3d {
                self.scenes.record(i, &self.cases3d[i], &self.applied);
                let response = ui.allocate_rect(rect, egui::Sense::drag());
                if let Some(recorded) = self.scenes.recorded_mut() {
                    let delta = response.drag_delta();
                    if delta != egui::Vec2::ZERO {
                        recorded.orbit = orbit_after_drag(recorded.orbit, delta);
                    }
                    if response.hovered() {
                        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                        if scroll != 0.0 {
                            recorded.scroll(scroll);
                        }
                    }
                }
                match self.scenes.shapes(ctx, rect, foreground, background) {
                    Ok(shapes) => ui.painter().extend(shapes.iter().cloned()),
                    Err(message) => {
                        // The drag allocation moved the cursor past the
                        // rect, so the message is placed inside it.
                        let text = egui::RichText::new(message).color(ui.visuals().error_fg_color);
                        ui.put(rect, egui::Label::new(text));
                    }
                }
                // The view's controls are drawn after the scene, so they
                // are painted over it. A change they make is projected on
                // the next frame.
                let mut flat_text = self.scenes.flat_text;
                if let Some(recorded) = self.scenes.recorded_mut() {
                    let mut changed = false;
                    let mut perspective = recorded.orbit.is_perspective();
                    let corner = ui.max_rect().min + egui::vec2(8.0, 8.0);
                    let area = Rect::from_min_size(corner, egui::vec2(260.0, 24.0));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                        ui.horizontal(|ui| {
                            if ui.button("Reset view").clicked() {
                                recorded.reset();
                                changed = true;
                            }
                            if ui.checkbox(&mut perspective, "Perspective").changed() {
                                recorded.set_perspective(perspective);
                                changed = true;
                            }
                            if ui.checkbox(&mut flat_text, "Flat text").changed() {
                                changed = true;
                            }
                        });
                    });
                    if changed {
                        ctx.request_repaint();
                    }
                }
                self.scenes.flat_text = flat_text;
                return;
            }
            if let Some(i) = stcs {
                match self.stcs_drawing(ctx, i, rect, foreground, background) {
                    Ok(drawing) => ui.painter().extend(drawing.shapes.iter().cloned()),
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
    use crate::cases_stcs::{SkyDocument, StcsCase, read_sky_document, stcs_case, stcs_cases};
    use crate::cases3d::{DemoCase3d, cases3d, record_scene};
    use eframe::egui::{self, Color32, Pos2, RawInput, Rect, Shape};
    use starlink_ast::grf::{Camera, Orbit};
    use starlink_ast::{Channel, StcsChan};
    use std::time::Duration;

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
        assert_eq!(app.cases.len(), cases().len() + 1);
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

    #[test]
    fn the_cds_layer_is_offered_only_at_its_order() {
        let polygon = stcs_case("polygon").unwrap();
        assert!(cds_available(&polygon, 8));
        assert!(!cds_available(&polygon, 10));
        assert!(!cds_available(&stcs_case("compound-union").unwrap(), 8));
    }

    #[test]
    fn the_moc_is_built_once_per_key() {
        let d = read_sky_document(stcs_case("polygon").unwrap().text)
            .unwrap()
            .unwrap();
        let mut cache = MocCache::default();
        for key in [(15, 8, true), (15, 8, true), (15, 6, true), (15, 8, false)] {
            cache.get_or_build(key, d.region.as_ref()).unwrap();
        }
        assert_eq!(cache.builds(), 3);
    }

    #[test]
    fn the_status_line_names_every_count() {
        let counts = StatusCounts {
            cells: 1525,
            filled: 1500,
            skipped: 25,
            ast_only: Some(12),
            cds_only: Some(40),
        };
        let s = status_text(8, &counts, Duration::from_millis(22), None);
        assert_eq!(
            s,
            "Order 8: 1525 cells, 1500 filled, 25 not filled; AST only 12, CDS only 40; add_region 0.022 s"
        );
        let counts = StatusCounts {
            cells: 0,
            filled: 0,
            skipped: 0,
            ast_only: None,
            cds_only: None,
        };
        let s = status_text(
            8,
            &counts,
            Duration::from_millis(1),
            Some("0 cells: the point contains no cell center"),
        );
        assert_eq!(
            s,
            "Order 8: 0 cells, 0 filled, 0 not filled; add_region 0.001 s; 0 cells: the point contains no cell center"
        );
    }

    /// The text of every text shape in `output`.
    fn texts(output: &egui::FullOutput) -> Vec<String> {
        output
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    /// One frame of `app` on a 1000 by 700 screen.
    fn update(app: &mut DemoApp) -> egui::FullOutput {
        let ctx = egui::Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 700.0))),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            eframe::App::update(app, ctx, &mut eframe::Frame::_new_kittest());
        })
    }

    #[test]
    fn an_stcs_case_with_the_moc_on_draws_cells_and_a_status() {
        let index = stcs_cases()
            .iter()
            .position(|c| c.name == "polygon")
            .unwrap();
        let mut app = DemoApp::default();
        app.select_stcs(index);
        app.moc = MocSettings {
            on: true,
            order: 8,
            min_equals_max: true,
            cds: true,
        };
        let output = update(&mut app);
        assert!(
            output
                .shapes
                .iter()
                .any(|c| matches!(c.shape, Shape::Mesh(_))),
            "no cell is filled"
        );
        let texts = texts(&output);
        assert!(
            texts.iter().any(|t| t.starts_with("Order 8: 154 cells")),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("Polygon ICRS")),
            "the STC-S text is shown"
        );
    }

    fn polygon_app() -> DemoApp {
        let index = stcs_cases()
            .iter()
            .position(|c| c.name == "polygon")
            .unwrap();
        let mut app = DemoApp::default();
        app.select_stcs(index);
        app
    }

    #[test]
    fn a_document_that_fails_to_read_shows_the_reader_message() {
        let mut app = polygon_app();
        let index = app.selected_stcs.unwrap();
        app.stcs_doc = Some((index, Err("the reader's message".to_owned())));
        let shown = texts(&update(&mut app));
        assert!(
            shown.iter().any(|t| t == "the reader's message"),
            "{shown:?}"
        );
        assert!(
            !shown.iter().any(|t| t.contains("no sky region")),
            "{shown:?}"
        );
        app.stcs_doc = Some((index, Ok(None)));
        let shown = texts(&update(&mut app));
        assert!(
            shown.iter().any(|t| t == "polygon has no sky region"),
            "{shown:?}"
        );
    }

    #[test]
    fn a_copy_error_is_listed_under_the_picture() {
        let mut app = polygon_app();
        app.copy_error = Some("Copy MOC: the copy failed".to_owned());
        let texts = texts(&update(&mut app));
        assert!(
            texts.iter().any(|t| t == "Copy MOC: the copy failed"),
            "{texts:?}"
        );
    }

    #[test]
    fn the_cds_layer_is_unchecked_where_it_is_unavailable() {
        let mut app = polygon_app();
        app.moc = MocSettings {
            on: true,
            order: 10,
            min_equals_max: true,
            cds: true,
        };
        app.order_edit = 10;
        update(&mut app);
        assert!(!app.moc.cds);
    }

    #[test]
    fn the_position_case_shows_why_its_moc_is_empty() {
        let index = stcs_cases()
            .iter()
            .position(|c| c.name == "position")
            .unwrap();
        let mut app = DemoApp::default();
        app.select_stcs(index);
        app.moc = MocSettings {
            on: true,
            order: 8,
            min_equals_max: true,
            cds: false,
        };
        let texts = texts(&update(&mut app));
        assert!(
            texts
                .iter()
                .any(|t| t.contains("the point contains no cell center")),
            "{texts:?}"
        );
    }

    #[test]
    fn a_refused_layer_is_reported_not_dropped() {
        // geo-c reads to a Circle on a SkyFrame with an Unknown system; made into a
        // SkyDocument by hand, its outline and Moc are refused while its grid is drawn.
        let text = crate::cases_stcs::DOCUMENTS
            .iter()
            .find(|(n, _)| *n == "geo-c")
            .unwrap()
            .1;
        let mut chan = StcsChan::from_string(text);
        chan.set_stcs_area(true);
        let obj = chan.read().unwrap().unwrap();
        let doc = SkyDocument {
            class: obj.class_name(),
            region: obj.as_region().unwrap().clone_region(),
            warnings: Vec::new(),
        };
        let case = StcsCase {
            name: "geo-c",
            text,
            moc_order: None,
            cds_moc: None,
        };
        let settings = MocSettings {
            on: true,
            order: 8,
            min_equals_max: true,
            cds: false,
        };
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
        let input = StcsCaseDraw {
            case: &case,
            doc: &doc,
            attr: "",
            settings,
            case_index: 0,
            foreground: Color32::WHITE,
            background: Color32::BLACK,
        };
        let drawing =
            run(|ctx| draw_stcs_case(ctx, rect, &input, &mut MocCache::default())).unwrap();
        assert!(!drawing.shapes.is_empty(), "the grid is drawn");
        // The refused layers leave nothing behind: the picture is the grid alone.
        let grid = run(|ctx| {
            let gbox = graphics_box(rect.width(), rect.height(), SKY_PLOT_BOX);
            let mut grf = EguiGrf::new(ctx, rect, Color32::WHITE, Color32::BLACK);
            build_sky_plot(&doc, case.name, "", gbox)
                .unwrap()
                .draw_grid(&mut grf)
                .unwrap();
            grf.into_shapes()
        });
        assert_eq!(drawing.shapes.len(), grid.len());
        assert!(drawing.shapes == grid, "the picture is more than the grid");
        assert_eq!(drawing.errors.len(), 2, "{:?}", drawing.errors);
        assert!(
            drawing.errors[0].starts_with("outline: ")
                && drawing.errors[1].starts_with("AST MOC: "),
            "{:?}",
            drawing.errors
        );
    }

    fn test1() -> DemoCase3d {
        *cases3d().iter().find(|c| c.name == "test1").unwrap()
    }

    #[test]
    fn projecting_a_scene_gives_shapes() {
        let case = test1();
        let (lbnd, ubnd) = gbox_corners(&case);
        let (orbit, window, center) = Orbit::auto(lbnd, ubnd).unwrap();
        let scene = record_scene(&case, case.attr, legible_scale(&window)).unwrap();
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
                true,
            )
        })
        .unwrap();
        assert!(!shapes.is_empty());
    }

    /// The font sizes of the text shapes in `shapes`.
    fn font_sizes(shapes: &[Shape]) -> Vec<f32> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some(t.galley.job.sections[0].format.font_id.size),
                _ => None,
            })
            .collect()
    }

    /// Seen from the horizon along the x axis, faces are edge on: drawn in
    /// their planes their labels shrink to a pixel or two, and flat they keep
    /// the size they have facing the camera.
    /// At the legible scale a character of text size 1 is a fiftieth of the
    /// window high, the nominal font at the center's depth, and perspective
    /// changes that by under a fifth across the box, so every flat label is
    /// within a fifth of the nominal font.
    #[test]
    fn flat_text_keeps_labels_readable_edge_on() {
        let case = test1();
        let (lbnd, ubnd) = gbox_corners(&case);
        let (orbit, window, center) = Orbit::auto(lbnd, ubnd).unwrap();
        let scene = record_scene(&case, case.attr, legible_scale(&window)).unwrap();
        let orbit = orbit.with_azimuth(0.0).with_elevation(0.0);
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0));
        let draw = |flat_text| {
            run(|ctx| {
                draw_scene(
                    ctx,
                    rect,
                    &scene,
                    orbit,
                    window,
                    center,
                    Color32::WHITE,
                    Color32::BLACK,
                    flat_text,
                )
            })
            .unwrap()
        };
        let in_plane = font_sizes(&draw(false));
        let flat = font_sizes(&draw(true));
        assert_eq!(in_plane.len(), flat.len());
        assert!(!flat.is_empty());
        let smallest = in_plane.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(smallest < 2.0, "{in_plane:?}");
        let nominal = crate::grf::BASE_FONT_SIZE;
        assert!(
            flat.iter()
                .all(|&s| (0.8 * nominal..=1.2 * nominal).contains(&s)),
            "{flat:?}"
        );
    }

    /// A case row that gives an `mm` scale is recorded at it, and one that
    /// gives none at the legible scale of its auto window.
    #[test]
    fn a_case_is_recorded_at_its_own_scale_or_the_legible_one() {
        let cases = cases3d();
        let (index, bigbox) = cases
            .iter()
            .enumerate()
            .find(|(_, c)| c.name == "bigbox")
            .unwrap();
        let (cube_index, cube) = (cases.len() - 1, cases.last().unwrap());
        assert_eq!(cube.mm, None);
        let mut cache = SceneCache::default();
        cache.record(index, bigbox, bigbox.attr);
        let scale = cache.recorded_mut().unwrap().scene.mm_per_world();
        assert_eq!(Some(scale), bigbox.mm);
        cache.record(cube_index, cube, cube.attr);
        let (lbnd, ubnd) = gbox_corners(cube);
        let (_, window, _) = Orbit::auto(lbnd, ubnd).unwrap();
        let scale = cache.recorded_mut().unwrap().scene.mm_per_world();
        assert_eq!(scale, legible_scale(&window));
        assert_ne!(scale, 200.0);
    }

    /// The text mode is part of the view: switching it projects again
    /// without recording again.
    #[test]
    fn switching_flat_text_reprojects() {
        let case = test1();
        let mut cache = SceneCache::default();
        assert!(cache.flat_text);
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0));
        for flat_text in [true, false, false] {
            cache.flat_text = flat_text;
            cache.record(0, &case, case.attr);
            let ok = run(|ctx| {
                cache
                    .shapes(ctx, rect, Color32::WHITE, Color32::BLACK)
                    .is_ok()
            });
            assert!(ok);
        }
        assert_eq!((cache.recordings, cache.projections), (1, 2));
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
            cache.record(0, &case, case.attr);
            let ok = run(|ctx| {
                cache
                    .shapes(ctx, rect, Color32::WHITE, Color32::BLACK)
                    .is_ok()
            });
            assert!(ok);
        }
        assert_eq!((cache.recordings, cache.projections), (1, 2));
    }

    fn auto_view() -> (Orbit, Window) {
        let (lbnd, ubnd) = gbox_corners(&test1());
        let (orbit, window, _) = Orbit::auto(lbnd, ubnd).unwrap();
        (orbit, window)
    }

    #[test]
    fn drag_turns_the_orbit() {
        let (orbit, _) = auto_view();
        let turned = orbit_after_drag(orbit, egui::vec2(100.0, 40.0));
        assert!((turned.azimuth() - (orbit.azimuth() - 50.0)).abs() < 1e-4);
        assert!((turned.elevation() - (orbit.elevation() + 20.0)).abs() < 1e-4);
    }

    fn recorded_test1() -> SceneCache {
        let case = test1();
        let mut cache = SceneCache::default();
        cache.record(0, &case, case.attr);
        cache
    }

    #[test]
    fn wheel_scales_the_window_in_both_modes() {
        let mut cache = recorded_test1();
        let recorded = cache.recorded_mut().unwrap();
        let (auto_orbit, auto_window) = recorded.auto;
        let width = |w: Window| w.x2() - w.x1();
        for perspective in [true, false] {
            recorded.reset();
            recorded.set_perspective(perspective);
            // Scrolling up by 50 points shrinks the window 1.1-fold, in
            // either mode, and the eye stays at the auto distance.
            recorded.scroll(50.0);
            assert!((recorded.zoom - 1.0 / 1.1).abs() < 1e-6, "{perspective}");
            assert_eq!(recorded.window(), auto_window.scaled(recorded.zoom));
            assert!(width(recorded.window()) < width(auto_window));
            assert_eq!(recorded.orbit.distance(), auto_orbit.distance());
            // The scale is clamped to [0.2, 10] of the auto window in
            // either mode.
            recorded.scroll(1e5);
            assert_eq!(recorded.zoom, 0.2, "{perspective}");
            recorded.scroll(-1e5);
            assert_eq!(recorded.zoom, 10.0, "{perspective}");
            assert_eq!(recorded.orbit.distance(), auto_orbit.distance());
        }
        // Switching the projection leaves the zoom alone.
        recorded.reset();
        recorded.scroll(120.0);
        let zoom = recorded.zoom;
        recorded.set_perspective(false);
        assert_eq!(recorded.zoom, zoom);
        recorded.set_perspective(true);
        assert_eq!(recorded.zoom, zoom);
    }

    #[test]
    fn reset_restores_the_auto_view() {
        let mut cache = recorded_test1();
        let recorded = cache.recorded_mut().unwrap();
        let auto = recorded.auto;
        recorded.orbit = orbit_after_drag(recorded.orbit, egui::vec2(30.0, -10.0));
        recorded.set_perspective(false);
        recorded.scroll(120.0);
        assert_ne!((recorded.orbit, recorded.zoom), (auto.0, 1.0));
        recorded.reset();
        assert_eq!((recorded.orbit, recorded.zoom), (auto.0, 1.0));
        let mut fresh = recorded_test1();
        assert_eq!(recorded.window(), fresh.recorded_mut().unwrap().window());
    }

    #[test]
    fn a_long_vertical_drag_stops_at_the_elevation_limit() {
        let (orbit, _) = auto_view();
        let up = orbit_after_drag(orbit, egui::vec2(0.0, 1000.0));
        assert_eq!(up.elevation(), 89.0);
        let down = orbit_after_drag(orbit, egui::vec2(0.0, -1000.0));
        assert_eq!(down.elevation(), -89.0);
    }

    #[test]
    fn a_bad_3d_attribute_shows_its_error_in_the_rect() {
        let mut app = DemoApp {
            selected3d: Some(0),
            applied: "nosuch=1".to_owned(),
            ..DemoApp::default()
        };
        let ctx = egui::Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0))),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            eframe::App::update(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        let mut found = None;
        for clipped in &output.shapes {
            if let Shape::Text(t) = &clipped.shape
                && t.galley.text().contains("nosuch")
            {
                found = Some(t.pos);
            }
        }
        let pos = found.expect("the error text is drawn");
        assert!(pos.y < 400.0, "{pos:?}");
    }

    #[test]
    fn the_view_controls_are_painted_over_the_scene() {
        let index = cases3d().iter().position(|c| c.name == "test1").unwrap();
        let mut app = DemoApp {
            selected3d: Some(index),
            ..DemoApp::default()
        };
        app.reset_attributes();
        let ctx = egui::Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_max(Pos2::ZERO, Pos2::new(800.0, 600.0))),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            eframe::App::update(&mut app, ctx, &mut eframe::Frame::_new_kittest());
        });
        let scene = match &app.scenes.view {
            Some((_, Ok(shapes))) => shapes.clone(),
            _ => panic!("the scene is projected"),
        };
        let last_scene = output
            .shapes
            .iter()
            .rposition(|c| c.shape == *scene.last().unwrap())
            .expect("the scene is painted");
        for label in ["Reset view", "Perspective", "Flat text"] {
            let at = output
                .shapes
                .iter()
                .position(|c| matches!(&c.shape, Shape::Text(t) if t.galley.text() == label))
                .unwrap_or_else(|| panic!("{label} is painted"));
            assert!(
                at > last_scene,
                "{label} at {at}, scene ends at {last_scene}"
            );
        }
    }
}
