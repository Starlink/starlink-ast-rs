// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The MOC layers of an STC-S document: a Moc built by AST from the document's
//! sky Region, and the CDS reference Moc read from the corpus, each turned
//! into cell polygons that the demo fills and outlines.
//!
//! The cells are AST's own: every boundary comes from `Moc::cell_boundary`
//! and is carried to graphics coordinates by the Plot's own mapping.
//! No third-party HEALPix geometry is used anywhere in the drawing path.
//! The CDS layer is drawn through the same code as the AST layer, so any
//! difference between the two layers is a difference in the cell sets rather
//! than in the drawing.

use std::time::{Duration, Instant};

use eframe::egui::epaint::Mesh;
use eframe::egui::{Color32, Pos2, Shape, Stroke};
use starlink_ast::Channel;
use starlink_ast::channel::MocChan;
use starlink_ast::constants::BAD_VALUE;
use starlink_ast::coords::PointSet;
use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::grf::Grf;
use starlink_ast::mappings::Mapping;
use starlink_ast::plot::{Draw, Plot};
use starlink_ast::regions::{CmpOperator, Moc, PointList, Region};

use crate::cases_stcs::{read_sky_document, stcs_case, stcs_cases};
use crate::sky_plot::is_whole_sky;

/// A Moc and the time AST took to fill it from the Region.
pub struct MocBuild {
    /// The Moc.
    pub moc: Moc,
    /// The time `add_region` took.
    pub elapsed: Duration,
}

/// A Moc of `region` at `order`; with `min_equals_max` MinOrder is set to the same order.
///
/// # Errors
///
/// Any error setting the orders or adding the Region.
pub fn build_moc(region: &dyn Region, order: i32, min_equals_max: bool) -> AstResult<MocBuild> {
    let mut moc = Moc::new();
    moc.set_max_order(order)?;
    if min_equals_max {
        moc.set_min_order(order);
    }
    let start = Instant::now();
    moc.add_region(CmpOperator::Or, region)?;
    Ok(MocBuild {
        moc,
        elapsed: start.elapsed(),
    })
}

/// The points per cell edge: `2^(slider - cell)`, at least 2 and at most 16.
///
/// The floor of 2 puts a point midway along every edge, so two consecutive
/// points of a whole cell are at most half an edge apart; that is what lets
/// [`cell_polygons`] tell a cell split by the projection's seam, whose
/// consecutive points can lie on opposite edges of the plot, from a whole
/// cell that is large on the plot.
pub fn subdivision(slider_order: i32, cell_order: i32) -> usize {
    let shift = (slider_order - cell_order).clamp(1, 4);
    1usize << shift
}

/// One cell of a Moc, as a polygon on the sky and, when it can be filled, on the Plot.
#[derive(Debug, Clone, PartialEq)]
pub struct CellPolygon {
    /// The cell's HEALPix order.
    pub order: i32,
    /// The cell's pixel number at that order.
    pub npix: i64,
    /// The cell's boundary on the sky (`Moc::cell_boundary`), radians.
    pub sky: Vec<[f64; 2]>,
    /// The boundary in graphics coordinates; `None` when the fill is skipped.
    pub graphics: Option<Vec<[f32; 2]>>,
}

/// The polygon of every cell of the Moc.
///
/// A cell's fill is skipped (`graphics` is `None`) when any of its points
/// transforms to a bad value or lies outside the Plot's graphics box, or when,
/// going round its points cyclically, two consecutive points differ in x by
/// more than half the box's width or in y by more than half its height.
/// That jump is how a cell split by the projection's seam shows: two of its
/// consecutive points lie on opposite edges of the plot, where the consecutive
/// points of a whole cell are at most half a cell edge apart, every cell being
/// drawn with at least two points per edge ([`subdivision`]).
///
/// The points of every cell are transformed together in one call, which
/// derives the Plot's mapping once rather than once per cell.
///
/// # Errors
///
/// Any error getting a cell or transforming the points.
pub fn cell_polygons(plot: &Plot, moc: &Moc, slider_order: i32) -> AstResult<Vec<CellPolygon>> {
    let ncell = moc.moc_length()?;
    let mut cells = Vec::with_capacity(ncell);
    for icell in 0..ncell {
        let (order, npix) = moc.get_cell(icell as i32)?;
        let sky = moc.cell_boundary(order, npix, subdivision(slider_order, order))?;
        cells.push(CellPolygon {
            order,
            npix,
            sky,
            graphics: None,
        });
    }
    let npoint: usize = cells.iter().map(|c| c.sky.len()).sum();
    if npoint == 0 {
        return Ok(cells);
    }
    let mut pts = PointSet::zeros(npoint, 2);
    for (i, p) in cells.iter().flat_map(|c| &c.sky).enumerate() {
        pts.set_point(i, p);
    }
    let out = plot.frameset().transform(&pts, false)?;
    let (xs, ys) = (out.axis(0), out.axis(1));
    let bounds = PlotBounds::of(plot);
    let mut offset = 0;
    for cell in &mut cells {
        let range = offset..offset + cell.sky.len();
        cell.graphics = bounds.fill(&xs[range.clone()], &ys[range]);
        offset += cell.sky.len();
    }
    Ok(cells)
}

/// The Plot's graphics box, as the lower and upper limits on each axis.
struct PlotBounds {
    x: (f64, f64),
    y: (f64, f64),
}

impl PlotBounds {
    fn of(plot: &Plot) -> Self {
        let [bx0, by0, bx1, by1] = plot.graphics_box();
        Self {
            x: (bx0.min(bx1), bx0.max(bx1)),
            y: (by0.min(by1), by0.max(by1)),
        }
    }

    /// The fill polygon of one cell's transformed points `xs` and `ys`, or
    /// `None` when [`cell_polygons`] skips the cell's fill.
    fn fill(&self, xs: &[f64], ys: &[f64]) -> Option<Vec<[f32; 2]>> {
        let ((xlo, xhi), (ylo, yhi)) = (self.x, self.y);
        if xs.iter().chain(ys).any(|&v| v == BAD_VALUE) {
            return None;
        }
        let outside =
            xs.iter().any(|&x| x < xlo || x > xhi) || ys.iter().any(|&y| y < ylo || y > yhi);
        let max_jump = |v: &[f64]| {
            v.iter()
                .zip(v.iter().cycle().skip(1))
                .map(|(a, b)| (b - a).abs())
                .fold(0.0, f64::max)
        };
        let seam = max_jump(xs) > 0.5 * (xhi - xlo) || max_jump(ys) > 0.5 * (yhi - ylo);
        if outside || seam {
            None
        } else {
            Some(
                xs.iter()
                    .zip(ys)
                    .map(|(&x, &y)| [x as f32, y as f32])
                    .collect(),
            )
        }
    }
}

/// The outline of every cell whose fill is skipped, through the Plot.
///
/// # Errors
///
/// Any error drawing.
pub fn draw_skipped_outlines(
    plot: &mut Plot,
    grf: &mut dyn Grf,
    cells: &[CellPolygon],
) -> AstResult<()> {
    for cell in cells.iter().filter(|c| c.graphics.is_none()) {
        let n = cell.sky.len();
        let mut pts = PointSet::zeros(n + 1, 2);
        for (i, p) in cell.sky.iter().chain(cell.sky.first()).enumerate() {
            pts.set_point(i, p);
        }
        plot.draw_poly_curve(grf, &pts)?;
    }
    Ok(())
}

/// One filled Mesh and one closed outline per filled cell.
///
/// The Mesh is a triangle fan about the mean of the cell's screen points: a
/// subdivided cell is not convex, and epaint fills only convex paths.
pub fn cell_shapes(
    cells: &[CellPolygon],
    to_screen: &dyn Fn(f32, f32) -> Pos2,
    fill: Color32,
    stroke: Stroke,
) -> Vec<Shape> {
    let mut shapes = Vec::new();
    for cell in cells {
        let Some(gr) = &cell.graphics else { continue };
        let points: Vec<Pos2> = gr.iter().map(|p| to_screen(p[0], p[1])).collect();
        let n = points.len();
        let sum = points.iter().fold(Pos2::ZERO, |a, p| a + p.to_vec2());
        let center = Pos2::new(sum.x / n as f32, sum.y / n as f32);
        let mut mesh = Mesh::default();
        for p in &points {
            mesh.colored_vertex(*p, fill);
        }
        mesh.colored_vertex(center, fill);
        for i in 0..n {
            mesh.add_triangle(i as u32, ((i + 1) % n) as u32, n as u32);
        }
        shapes.push(Shape::mesh(mesh));
        shapes.push(Shape::closed_line(points, stroke));
    }
    shapes
}

/// The Moc held by MOC text (the CDS reference layer).
///
/// # Errors
///
/// `ErrorCode::Badin` when the text holds no Moc, or any error reading it.
pub fn read_cds_moc(text: &str) -> AstResult<Moc> {
    let mut chan = MocChan::from_string(text);
    let object = chan.read()?;
    object
        .as_ref()
        .and_then(|o| o.as_region())
        .and_then(|r| r.as_any().downcast_ref::<Moc>())
        .cloned()
        .ok_or_else(|| AstError::new(ErrorCode::Badin, "the MOC text holds no Moc"))
}

/// The cells in one Moc and not the other: (only in `a`, only in `b`).
fn one_sided(a: &Moc, b: &Moc) -> AstResult<(Moc, Moc)> {
    let mut xor = a.clone();
    xor.add_region(CmpOperator::Xor, b)?;
    // An empty Moc takes the whole of any Region added to it, so an empty
    // symmetric difference must not be combined again.
    if xor.moc_length()? == 0 {
        return Ok((xor.clone(), xor));
    }
    let mut only_a = xor.clone();
    only_a.add_region(CmpOperator::And, a)?;
    let mut only_b = xor;
    only_b.add_region(CmpOperator::And, b)?;
    Ok((only_a, only_b))
}

/// The cells of `fullin` that `ast` lacks and the cells of `ast` that `overlap` lacks.
///
/// `fullin` holds the cells wholly inside a region and `overlap` the cells it
/// touches, so a Moc following the center rule lies between them and both
/// results are empty.
///
/// # Errors
///
/// Any error combining the Mocs.
pub fn bracket_violations(ast: &Moc, fullin: &Moc, overlap: &Moc) -> AstResult<(Moc, Moc)> {
    let (below, _) = one_sided(fullin, ast)?;
    let (above, _) = one_sided(ast, overlap)?;
    Ok((below, above))
}

/// The cells of `overlap` that `fullin` lacks: those the region touches without containing.
///
/// # Errors
///
/// Any error combining the Mocs.
pub fn overlap_only(fullin: &Moc, overlap: &Moc) -> AstResult<Moc> {
    Ok(one_sided(overlap, fullin)?.0)
}

/// Why a Moc has no cells, when it has none.
///
/// A Region in a sky Frame is always bounded, so a Region covering the whole
/// sky is recognized by having no bounds on the sky, as the sky plot does.
///
/// # Errors
///
/// Any error getting the Moc's length or the Region's boundedness.
pub fn empty_reason(region: &dyn Region, moc: &Moc) -> AstResult<Option<&'static str>> {
    if moc.moc_length()? != 0 {
        return Ok(None);
    }
    Ok(Some(if region.as_any().is::<PointList>() {
        "0 cells: the point contains no cell center"
    } else if !region.is_bounded()? || is_whole_sky(region)? {
        "0 cells: the C library's Moc of a Region covering the whole sky is empty (Starlink/ast issue 116)"
    } else {
        "0 cells: no cell center lies inside the region at this order"
    }))
}

/// The string MOC of the named corpus document at `order`, for the command line.
///
/// # Errors
///
/// The message of the document lookup or of any AST error.
pub fn moc_text(document: &str, order: i32) -> Result<String, String> {
    let Some(case) = stcs_case(document) else {
        let names: Vec<&str> = stcs_cases().iter().map(|c| c.name).collect();
        return Err(format!(
            "no STC-S document named {document}; the names are {}",
            names.join(", ")
        ));
    };
    let run = || -> AstResult<String> {
        let doc = read_sky_document(case.text)?.ok_or_else(|| {
            AstError::new(ErrorCode::Badin, format!("{document} has no sky region"))
        })?;
        build_moc(doc.region.as_ref(), order, true)?
            .moc
            .get_moc_string(false)
    };
    run().map_err(|e| e.message().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cases::graphics_box;
    use crate::cases_stcs::SkyDocument;
    use crate::sky_plot::{SKY_PLOT_BOX, build_sky_plot};
    use starlink_ast::grf::LogGrf;

    fn doc(name: &str) -> SkyDocument {
        read_sky_document(stcs_case(name).unwrap().text)
            .unwrap()
            .unwrap()
    }

    fn plot_of(doc: &SkyDocument, name: &str) -> Plot {
        build_sky_plot(doc, name, "", graphics_box(800.0, 600.0, SKY_PLOT_BOX)).unwrap()
    }

    #[test]
    fn subdivision_is_a_power_of_two_capped_at_16() {
        assert_eq!(subdivision(8, 8), 2);
        assert_eq!(subdivision(8, 6), 4);
        assert_eq!(subdivision(8, 0), 16);
        assert_eq!(subdivision(3, 5), 2);
    }

    #[test]
    fn every_cell_of_a_small_circle_is_filled() {
        // A coarse interior cell of a small region can span most of the plot
        // without straddling a seam; it must still be filled.
        for name in ["stcs-ex1", "teb-timescale"] {
            let d = doc(name);
            let plot = plot_of(&d, name);
            let moc = build_moc(d.region.as_ref(), 8, true).unwrap().moc;
            let cells = cell_polygons(&plot, &moc, 8).unwrap();
            assert!(cells.iter().any(|c| c.order < 8), "{name}");
            let [bx0, by0, bx1, by1] = plot.graphics_box();
            for c in &cells {
                // A boundary cell may reach past the plot box, which skips its
                // fill by the other rule; every other cell must be filled.
                let mut pts = PointSet::zeros(c.sky.len(), 2);
                for (i, p) in c.sky.iter().enumerate() {
                    pts.set_point(i, p);
                }
                let out = plot.frameset().transform(&pts, false).unwrap();
                let off_box = out
                    .axis(0)
                    .iter()
                    .any(|&x| x < bx0.min(bx1) || x > bx0.max(bx1))
                    || out
                        .axis(1)
                        .iter()
                        .any(|&y| y < by0.min(by1) || y > by0.max(by1));
                assert!(
                    c.graphics.is_some() || (c.order == 8 && off_box),
                    "{name}: cell {}/{} is not filled",
                    c.order,
                    c.npix
                );
            }
        }
    }

    #[test]
    fn every_moc_document_has_a_polygon_per_cell_at_order_8() {
        for case in stcs_cases().into_iter().filter(|c| c.moc_order == Some(8)) {
            let d = read_sky_document(case.text).unwrap().unwrap();
            let plot = plot_of(&d, case.name);
            let built = build_moc(d.region.as_ref(), 8, true).unwrap();
            let cells = cell_polygons(&plot, &built.moc, 8).unwrap();
            assert_eq!(
                cells.len(),
                built.moc.moc_length().unwrap(),
                "{}",
                case.name
            );
            if case.name == "polygon" {
                assert_eq!(cells.len(), 154);
            }
            if case.name == "adass2010-figure1-nobox" {
                assert_eq!(cells.len(), 1525);
            }
        }
    }

    #[test]
    fn every_sky_document_has_a_moc_at_order_8() {
        // The spec's list of documents whose Moc the library refuses is empty today;
        // a document joining it is a change to report, so every one must build.
        for case in stcs_cases() {
            let d = read_sky_document(case.text).unwrap().unwrap();
            build_moc(d.region.as_ref(), 8, true).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        }
    }

    #[test]
    fn the_all_sky_cds_layer_is_twelve_cells_outlined_and_partly_filled() {
        let case = stcs_case("allsky").unwrap();
        let d = read_sky_document(case.text).unwrap().unwrap();
        let mut plot = plot_of(&d, "allsky");
        let cds = read_cds_moc(case.cds_overlap.unwrap()).unwrap();
        assert_eq!(cds.moc_length().unwrap(), 12);
        let cells = cell_polygons(&plot, &cds, 8).unwrap();
        assert_eq!(cells.len(), 12);
        assert!(cells.iter().all(|c| c.order == 0 && c.sky.len() == 64));
        let skipped = cells.iter().filter(|c| c.graphics.is_none()).count();
        assert!(skipped > 0 && skipped < 12, "{skipped} skipped");
        let mut grf = LogGrf::new(Vec::new());
        draw_skipped_outlines(&mut plot, &mut grf, &cells).unwrap();
        let text = String::from_utf8(grf.finish().unwrap()).unwrap();
        // The Plot breaks a straddling cell's curve at the seam, so each skipped
        // cell gives at least one open polyline.
        let lines = text.matches("GLine").count();
        assert!(
            lines >= skipped,
            "{lines} lines for {skipped} skipped cells"
        );
    }

    #[test]
    fn cells_behind_a_tan_projection_are_skipped() {
        // The twelve order-0 cells on the TAN plot of a small region: no panic, and
        // every cell that transforms badly or lies off the plot is skipped.
        let d = doc("ellipse");
        let plot = plot_of(&d, "ellipse");
        let cds = read_cds_moc(stcs_case("allsky").unwrap().cds_overlap.unwrap()).unwrap();
        let cells = cell_polygons(&plot, &cds, 8).unwrap();
        assert_eq!(cells.len(), 12);
        assert!(cells.iter().all(|c| c.graphics.is_none()));
    }

    #[test]
    fn the_position_moc_is_empty_for_a_stated_reason() {
        let d = doc("position");
        let built = build_moc(d.region.as_ref(), 8, true).unwrap();
        assert_eq!(built.moc.moc_length().unwrap(), 0);
        assert_eq!(
            empty_reason(d.region.as_ref(), &built.moc).unwrap(),
            Some("0 cells: the point contains no cell center")
        );
        let d = doc("allsky");
        let built = build_moc(d.region.as_ref(), 8, true).unwrap();
        assert!(
            empty_reason(d.region.as_ref(), &built.moc)
                .unwrap()
                .unwrap()
                .contains("issue 116")
        );
        let d = doc("polygon");
        let built = build_moc(d.region.as_ref(), 8, true).unwrap();
        assert_eq!(empty_reason(d.region.as_ref(), &built.moc).unwrap(), None);
        // At AST's default MinOrder the search descends along the boundary of a
        // small circle and finds the 25 cells of the C library's capture at order 8.
        let d = doc("circle-error-range");
        let built = build_moc(d.region.as_ref(), 8, false).unwrap();
        assert_eq!(built.moc.moc_length().unwrap(), 25);
        assert_eq!(empty_reason(d.region.as_ref(), &built.moc).unwrap(), None);
        // At order 4 a cell is wider than the circle, whose radius is one degree,
        // and no cell center lies inside it.
        let built = build_moc(d.region.as_ref(), 4, false).unwrap();
        assert_eq!(built.moc.moc_length().unwrap(), 0);
        assert_eq!(
            empty_reason(d.region.as_ref(), &built.moc).unwrap(),
            Some("0 cells: no cell center lies inside the region at this order")
        );
    }

    fn moc_of(text: &str) -> Moc {
        read_cds_moc(text).unwrap()
    }

    #[test]
    fn a_moc_inside_the_bracket_has_no_violations() {
        let ast = moc_of("8/100");
        let (below, above) =
            bracket_violations(&ast, &moc_of("8/100"), &moc_of("8/100-102")).unwrap();
        assert_eq!(below.moc_length().unwrap(), 0);
        assert_eq!(above.moc_length().unwrap(), 0);
    }

    #[test]
    fn a_missing_full_in_cell_is_below_and_a_cell_outside_the_overlap_is_above() {
        let (below, above) = bracket_violations(
            &moc_of("8/100 200"),
            &moc_of("8/100 101"),
            &moc_of("8/100-102"),
        )
        .unwrap();
        assert_eq!(below.moc_length().unwrap(), 1);
        assert_eq!(above.moc_length().unwrap(), 1);
        assert_eq!(below.get_moc_string(false).unwrap().trim(), "8/101");
        assert_eq!(above.get_moc_string(false).unwrap().trim(), "8/200");
    }

    #[test]
    fn the_overlap_only_cells_are_those_the_full_in_set_lacks() {
        let only = overlap_only(&moc_of("8/100 101"), &moc_of("8/100-102")).unwrap();
        assert_eq!(only.get_moc_string(false).unwrap().trim(), "8/102");
    }

    /// The corpus rows whose AST Moc is empty while the CDS full-in set is not, each with the reason.
    const EMPTY_AST_MOC_ROWS: &[(&str, &str)] = &[
        (
            "allsky",
            "AllSky reads as a negated NullRegion, whose Moc C makes empty",
        ),
        (
            "allsky-fillfactor",
            "AllSky reads as a negated NullRegion, whose Moc C makes empty",
        ),
        (
            "union-allsky",
            "the Union simplifies to a negated NullRegion, whose Moc C makes empty",
        ),
        (
            "timeinterval-allsky",
            "the Interval's sky axes are unbounded, and C makes its Moc empty",
        ),
    ];

    #[test]
    fn every_corpus_moc_lies_within_the_cds_bracket() {
        let mut checked = 0;
        for case in stcs_cases() {
            let (Some(overlap), Some(fullin), Some(order)) =
                (case.cds_overlap, case.cds_fullin, case.moc_order)
            else {
                continue;
            };
            let d = read_sky_document(case.text).unwrap().unwrap();
            let ast = build_moc(d.region.as_ref(), order, true).unwrap().moc;
            let (below, above) =
                bracket_violations(&ast, &moc_of(fullin), &moc_of(overlap)).unwrap();
            let (below, above) = (below.moc_length().unwrap(), above.moc_length().unwrap());
            if let Some((_, why)) = EMPTY_AST_MOC_ROWS.iter().find(|(n, _)| *n == case.name) {
                // The AST Moc is empty, so every full-in cell is below it.
                assert_eq!(ast.moc_length().unwrap(), 0, "{} ({why})", case.name);
                // The full-in set of each is the twelve base cells.
                assert_eq!(
                    (below, above),
                    (12, 0),
                    "{} ({why}): {below}, {above}",
                    case.name
                );
            } else {
                assert_eq!((below, above), (0, 0), "{}", case.name);
            }
            checked += 1;
        }
        assert_eq!(checked, 20);
    }

    #[test]
    fn cell_shapes_give_a_mesh_and_an_outline_per_filled_cell() {
        let d = doc("polygon");
        let plot = plot_of(&d, "polygon");
        let moc = build_moc(d.region.as_ref(), 6, true).unwrap().moc;
        let cells = cell_polygons(&plot, &moc, 6).unwrap();
        let filled = cells.iter().filter(|c| c.graphics.is_some()).count();
        assert!(filled > 0);
        let shapes = cell_shapes(
            &cells,
            &|x, y| Pos2::new(x, 600.0 - y),
            Color32::RED,
            Stroke::new(1.0_f32, Color32::WHITE),
        );
        assert_eq!(
            shapes
                .iter()
                .filter(|s| matches!(s, Shape::Mesh(_)))
                .count(),
            filled
        );
        assert_eq!(
            shapes
                .iter()
                .filter(|s| matches!(s, Shape::Path(_)))
                .count(),
            filled
        );
    }

    #[test]
    fn moc_text_is_the_string_moc() {
        let d = doc("polygon");
        let moc = build_moc(d.region.as_ref(), 8, true).unwrap().moc;
        assert_eq!(
            moc_text("polygon", 8).unwrap(),
            moc.get_moc_string(false).unwrap()
        );
        let err = moc_text("nosuch", 8).unwrap_err();
        assert!(err.contains("nosuch") && err.contains("polygon"), "{err}");
        assert!(moc_text("polygon", 99).is_err());
    }
    #[test]
    fn a_batched_cell_equals_its_own_transform() {
        let d = doc("polygon");
        let plot = plot_of(&d, "polygon");
        let moc = build_moc(d.region.as_ref(), 8, true).unwrap().moc;
        let cells = cell_polygons(&plot, &moc, 8).unwrap();
        let mut compared = 0;
        for c in [&cells[0], &cells[cells.len() / 2], &cells[cells.len() - 1]] {
            let sky = moc
                .cell_boundary(c.order, c.npix, subdivision(8, c.order))
                .unwrap();
            assert_eq!(sky, c.sky);
            let mut pts = PointSet::zeros(sky.len(), 2);
            for (i, p) in sky.iter().enumerate() {
                pts.set_point(i, p);
            }
            let out = plot.frameset().transform(&pts, false).unwrap();
            let alone: Vec<[f32; 2]> = out
                .axis(0)
                .iter()
                .zip(out.axis(1))
                .map(|(&x, &y)| [x as f32, y as f32])
                .collect();
            let bounds = PlotBounds::of(&plot);
            let fill = bounds.fill(out.axis(0), out.axis(1));
            assert_eq!(
                c.graphics.is_some(),
                fill.is_some(),
                "{}/{}",
                c.order,
                c.npix
            );
            if let Some(graphics) = &c.graphics {
                assert_eq!(*graphics, alone, "{}/{}", c.order, c.npix);
                compared += 1;
            }
        }
        assert!(compared > 0, "no compared cell is filled");
    }
}
