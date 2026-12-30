// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The STC-S group's drawing: the MOC settings, the Moc cache, the status
//! line's text and the layered drawing of one case, its grid, its Region and
//! its MOC layers.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use eframe::egui::{self, Color32, Rect, Shape, Stroke};
use starlink_ast::error::AstResult;
use starlink_ast::plot::{Draw, Plot};
use starlink_ast::regions::Region;

use crate::cases::{MIN_SIDE, graphics_box};
use crate::cases_stcs::{SkyDocument, StcsCase};
use crate::moc_layer::{
    MocBuild, bracket_violations, build_moc, cell_polygons, cell_shapes, draw_skipped_outlines,
    empty_reason, overlap_only, read_cds_moc,
};
use crate::sky_plot::{SKY_PLOT_BOX, build_sky_plot, draw_document};
use starlink_ast_egui::EguiGrf;

/// What the MOC controls ask for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MocSettings {
    /// Whether the AST MOC layer is drawn.
    pub on: bool,
    /// The Moc's MaxOrder.
    pub order: i32,
    /// Whether MinOrder is set to MaxOrder, so the search tests every cell of
    /// the bounding box at the requested order instead of descending along the
    /// region's boundary from the default MinOrder; both find the same cells
    /// and differ in the time they take.
    pub min_equals_max: bool,
    /// Whether the CDS bracket layer is drawn, when [`cds_available`].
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

/// Whether the CDS bracket can be drawn: the case has a `.moc` and a `.fullin.moc` and the order is its order.
pub fn cds_available(case: &StcsCase, order: i32) -> bool {
    case.cds_overlap.is_some() && case.cds_fullin.is_some() && case.moc_order == Some(order)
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
    /// The cells of the CDS full-in set the AST Moc lacks, when the CDS bracket is drawn.
    pub below_fullin: Option<usize>,
    /// The cells of the AST Moc the CDS overlap set lacks, when the CDS bracket is drawn.
    pub above_overlap: Option<usize>,
}

/// The status line's text.
///
/// The below-full-in and above-overlap counts are given only when both are, and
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
        below_fullin,
        above_overlap,
    } = *counts;
    let mut text = format!("Order {order}: {cells} cells, {filled} filled, {skipped} not filled");
    if let (Some(below), Some(above)) = (below_fullin, above_overlap) {
        text.push_str(&format!(
            "; CDS bracket: {below} below full-in, {above} above overlap"
        ));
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
/// The outline of the AST MOC layer's cells, and of its cells outside the CDS overlap set.
const AST_LINE: Color32 = Color32::from_rgb(0x00, 0xFF, 0x00);
/// The fill of the CDS full-in cells: PGPLOT color 6's hue (magenta),
/// so that a cell in both layers reads as a mixed color.
const CDS_FILL: Color32 = Color32::from_rgba_premultiplied(60, 0, 60, 60);
/// The outline of the CDS bracket's cells, and of its full-in cells the AST MOC lacks.
const CDS_LINE: Color32 = Color32::from_rgb(0xFF, 0x00, 0xFF);
/// The width of a cell's outline, in points.
const CELL_LINE_WIDTH: f32 = 0.5;
/// The width of the outline of a cell that violates the bracket, in points.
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

/// The numbers of cells below the CDS full-in set and above the CDS overlap set.
type ViolationCounts = (usize, usize);

/// The CDS bracket layer read from the full-in and overlap texts: its shapes,
/// and the counts of cells below the full-in set and above the overlap set
/// when `ast` is given.
///
/// The full-in cells are filled and outlined in the CDS color and the cells
/// the region touches without containing (`overlap` minus `fullin`) are
/// outlined only.
/// A cell of the full-in set that the AST Moc lacks gets a heavier CDS
/// outline, and a cell of the AST Moc outside the overlap set a heavier AST
/// outline.
///
/// Everything that can fail is computed before anything is drawn, and the
/// drawing goes into the layer's own `grf`, so a refused layer leaves
/// nothing behind.
fn cds_moc_layer(
    plot: &mut Plot,
    mut grf: EguiGrf,
    texts: (&str, &str),
    order: i32,
    ast: Option<&AstLayer>,
) -> AstResult<(Vec<Shape>, Option<ViolationCounts>)> {
    let (overlap_text, fullin_text) = texts;
    let overlap = read_cds_moc(overlap_text)?;
    let fullin = read_cds_moc(fullin_text)?;
    let fullin_polygons = cell_polygons(plot, &fullin, order)?;
    let touched_polygons = cell_polygons(plot, &overlap_only(&fullin, &overlap)?, order)?;
    let mut violations = Vec::new();
    let mut counts = None;
    if let Some(ast) = ast {
        let (below, above) = bracket_violations(&ast.build.moc, &fullin, &overlap)?;
        violations.push((cell_polygons(plot, &below, order)?, CDS_LINE));
        violations.push((cell_polygons(plot, &above, order)?, AST_LINE));
        counts = Some((below.moc_length()?, above.moc_length()?));
    }
    draw_skipped_outlines(plot, &mut grf, &fullin_polygons)?;
    draw_skipped_outlines(plot, &mut grf, &touched_polygons)?;
    let to_screen = |x, y| grf.to_screen(x, y);
    let stroke = Stroke::new(CELL_LINE_WIDTH, CDS_LINE);
    let mut cells = cell_shapes(&fullin_polygons, &to_screen, CDS_FILL, stroke);
    let outlines = cell_shapes(&touched_polygons, &to_screen, Color32::TRANSPARENT, stroke);
    cells.extend(
        outlines
            .into_iter()
            .filter(|s| !matches!(s, Shape::Mesh(_))),
    );
    for (polygons, line) in &violations {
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
/// [`cds_available`], the CDS bracket layer: the full-in cells filled, the
/// cells only the overlap set holds outlined, and the cells that break the
/// bracket (full-in cells the AST MOC lacks, AST cells outside the overlap
/// set) marked.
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
        && let (Some(overlap), Some(fullin)) = (case.cds_overlap, case.cds_fullin)
    {
        match cds_moc_layer(
            &mut plot,
            new_grf(),
            (overlap, fullin),
            settings.order,
            ast.as_ref(),
        ) {
            Ok((layer_shapes, violations)) => {
                shapes.extend(layer_shapes);
                counts = violations;
            }
            Err(e) => errors.push(format!("CDS bracket: {}", e.message())),
        }
    }
    let status = ast.map_or_else(String::new, |ast| {
        let status_counts = StatusCounts {
            cells: ast.cells,
            filled: ast.filled,
            skipped: ast.cells - ast.filled,
            below_fullin: counts.map(|c| c.0),
            above_overlap: counts.map(|c| c.1),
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

/// What reading an STC-S case's document gave: the document, `None` when it
/// has no sky region, or the reader's message.
pub type DocumentRead = Result<Option<Rc<SkyDocument>>, String>;

/// The document of STC-S case `name` from what reading it gave, or the text
/// shown in its place: the reader's message when the read failed, or that the
/// case has no sky region.
pub fn read_document<'a>(name: &str, read: &'a DocumentRead) -> Result<&'a SkyDocument, String> {
    match read {
        Ok(Some(doc)) => Ok(doc),
        Ok(None) => Err(format!("{name} has no sky region")),
        Err(message) => Err(message.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cases_stcs::{read_sky_document, stcs_case};
    use crate::test_support::run;
    use eframe::egui::Pos2;
    use starlink_ast::{Channel, StcsChan};

    #[test]
    fn the_cds_layer_is_offered_only_at_its_order() {
        let polygon = stcs_case("polygon").unwrap();
        assert!(cds_available(&polygon, 8));
        assert!(!cds_available(&polygon, 10));
        assert!(!cds_available(&stcs_case("compound-union").unwrap(), 8));
        let no_fullin = StcsCase {
            cds_fullin: None,
            ..polygon
        };
        assert!(!cds_available(&no_fullin, 8));
        let no_overlap = StcsCase {
            cds_overlap: None,
            ..polygon
        };
        assert!(!cds_available(&no_overlap, 8));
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
            below_fullin: Some(12),
            above_overlap: Some(40),
        };
        let s = status_text(8, &counts, Duration::from_millis(22), None);
        assert_eq!(
            s,
            "Order 8: 1525 cells, 1500 filled, 25 not filled; CDS bracket: 12 below full-in, 40 above overlap; add_region 0.022 s"
        );
        let counts = StatusCounts {
            cells: 0,
            filled: 0,
            skipped: 0,
            below_fullin: None,
            above_overlap: None,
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
            cds_overlap: None,
            cds_fullin: None,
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
}
