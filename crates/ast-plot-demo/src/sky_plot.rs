// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The sky plot of an STC-S document: an ICRS grid synthesized around the
//! document's sky Region, with the Region's outline or points drawn on it.
//!
//! The grid comes from a FITS header made up for the purpose.
//! Its projection and scale follow the Region's extent, so that the Region fills most of the image.
//! A Region with no finite extent is drawn on the whole sky.

use starlink_ast::error::{AstError, AstResult, ErrorCode};
use starlink_ast::frames::{FrameRef, FrameSearch};
use starlink_ast::grf::Grf;
use starlink_ast::mappings::Mapping;
use starlink_ast::plot::{Draw, Plot};
use starlink_ast::regions::{PointList, Region};

use crate::cases::plot_from_header;
use crate::cases_stcs::SkyDocument;
use crate::settings::apply_settings;

/// The image is `IMAGE_SIZE` by `IMAGE_SIZE` pixels, CRPIX at its center.
pub const IMAGE_SIZE: i32 = 1000;

/// The plot box of every sky plot: the image's pixel grid.
pub const SKY_PLOT_BOX: [f64; 4] = [0.5, 0.5, IMAGE_SIZE as f64 + 0.5, IMAGE_SIZE as f64 + 0.5];

/// An extent below this, in degrees, is drawn at this (circle-arcsec, position).
pub const MIN_EXTENT_DEG: f64 = 0.1;

/// The marker type a PointList's points are drawn with (PGPLOT's cross).
pub const MARKER: i32 = 2;

/// The region's center in radians and its extent in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyExtent {
    /// Right ascension in `[0, 2pi)` and declination, in radians.
    pub center: [f64; 2],
    /// The larger of the region's width on the sky and its height, in degrees.
    pub extent_deg: f64,
}

/// The center and extent of a sky Region from its bounds.
///
/// A region across RA 0 has its upper RA bound above the lower one by 2pi.
/// Returns `None` when a bound is not finite (an unbounded axis has the largest finite value of either sign) or the upper declination bound is below the lower, as a region with no bounds on the sky has.
///
/// # Errors
///
/// Any error the Region gives for its bounds.
pub fn sky_extent(region: &dyn Region) -> AstResult<Option<SkyExtent>> {
    let (lbnd, ubnd) = region.get_region_bounds()?;
    if lbnd.len() < 2 || ubnd.len() < 2 {
        return Ok(None);
    }
    let bounded = |v: &f64| v.is_finite() && v.abs() < f64::MAX;
    if !lbnd[..2].iter().chain(&ubnd[..2]).all(bounded) || ubnd[1] < lbnd[1] {
        return Ok(None);
    }
    let (ra_lo, mut ra_hi) = (lbnd[0], ubnd[0]);
    if ra_hi < ra_lo {
        ra_hi += std::f64::consts::TAU;
    }
    let ra = (0.5 * (ra_lo + ra_hi)).rem_euclid(std::f64::consts::TAU);
    let dec = 0.5 * (lbnd[1] + ubnd[1]);
    let ra_span = (ra_hi - ra_lo) * dec.cos();
    let dec_span = ubnd[1] - lbnd[1];
    Ok(Some(SkyExtent {
        center: [ra, dec],
        extent_deg: ra_span.max(dec_span).to_degrees(),
    }))
}

/// The projection code for a Region of the given extent in degrees:
/// `"TAN"` under 30 degrees, `"ZEA"` under 150, else `"AIT"`.
/// No extent is the whole sky, `"AIT"`.
pub fn projection_for(extent_deg: Option<f64>) -> &'static str {
    match extent_deg {
        Some(e) if e < 30.0 => "TAN",
        Some(e) if e < 150.0 => "ZEA",
        _ => "AIT",
    }
}

/// The FITS header, one card per line, of an ICRS image centered on the
/// extent's center (the origin for `None`) that holds the extent in 80 per
/// cent of its width, or the whole sky for a missing or large extent.
pub fn sky_header(extent: Option<&SkyExtent>) -> String {
    let deg = extent.map(|e| e.extent_deg);
    let proj = projection_for(deg);
    let scale = match deg {
        Some(e) if proj != "AIT" => e.max(MIN_EXTENT_DEG) / 0.8 / f64::from(IMAGE_SIZE),
        _ => 0.36,
    };
    let (crval1, crval2) = extent.map_or((0.0, 0.0), |e| {
        (e.center[0].to_degrees(), e.center[1].to_degrees())
    });
    let crpix = f64::from(IMAGE_SIZE) / 2.0 + 0.5;
    format!(
        "NAXIS1  = {IMAGE_SIZE}\n\
         NAXIS2  = {IMAGE_SIZE}\n\
         CTYPE1  = 'RA---{proj}'\n\
         CTYPE2  = 'DEC--{proj}'\n\
         CRPIX1  = {crpix}\n\
         CRPIX2  = {crpix}\n\
         CRVAL1  = {crval1}\n\
         CRVAL2  = {crval2}\n\
         CDELT1  = {}\n\
         CDELT2  = {scale}\n\
         RADESYS = 'ICRS'\n",
        -scale
    )
}

/// The Plot of a document: an ICRS grid fitted to its Region, titled `name`,
/// in `gbox`, with the settings `attr` applied.
///
/// # Errors
///
/// Any error finding the extent, building the Plot or applying `attr`.
pub fn build_sky_plot(
    doc: &SkyDocument,
    name: &str,
    attr: &str,
    gbox: [f32; 4],
) -> AstResult<Plot> {
    let extent = sky_extent(doc.region.as_ref())?;
    let header = sky_header(extent.as_ref());
    let mut plot = plot_from_header(&header, name, "", gbox, SKY_PLOT_BOX, name)?;
    apply_settings(&mut plot, attr)?;
    Ok(plot)
}

/// Draw the document's Region on the Plot: the points of a PointList as
/// markers, any other Region as its outline.
///
/// # Errors
///
/// - `ErrorCode::Nocnv` when the Region's points cannot be converted to the
///   Plot's current Frame.
/// - Any error getting the points or drawing.
pub fn draw_document(plot: &mut Plot, grf: &mut dyn Grf, doc: &SkyDocument) -> AstResult<()> {
    let region = doc.region.as_ref();
    if region.as_any().downcast_ref::<PointList>().is_none() {
        return plot.draw_region_outline(grf, region);
    }
    let points = region.region_points()?;
    let mut from = region.get_region_frame();
    let mut to = plot.frameset().frame(FrameRef::Current)?.snapshot();
    let Some(cvt) = from.convert_to(to.as_mut(), &[])? else {
        return Err(AstError::new(
            ErrorCode::Nocnv,
            "the region's points cannot be converted to the Plot's current Frame",
        ));
    };
    let positions = cvt.transform(&points, true)?;
    plot.draw_mark(grf, &positions, MARKER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cases::graphics_box;
    use crate::cases_stcs::{read_sky_document, stcs_case, stcs_cases};
    use starlink_ast::frames::{BasicFrameBuilder, SkyFrame, SkySystem};
    use starlink_ast::grf::{LogGrf, SvgGrf, SvgOptions};
    use starlink_ast::regions::{CircleBuilder, PointListBuilder};

    fn doc(name: &str) -> SkyDocument {
        read_sky_document(stcs_case(name).unwrap().text)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn projection_follows_the_extent() {
        assert_eq!(projection_for(Some(5.0)), "TAN");
        assert_eq!(projection_for(Some(60.0)), "ZEA");
        assert_eq!(projection_for(Some(200.0)), "AIT");
        assert_eq!(projection_for(None), "AIT");
    }

    #[test]
    fn the_extent_of_the_corpus_regions() {
        let e = sky_extent(doc("ellipse").region.as_ref()).unwrap().unwrap();
        assert!(
            (e.center[0].to_degrees() - 10.0).abs() < 0.05
                && (e.center[1].to_degrees() - 20.0).abs() < 0.05,
            "{:?}",
            e.center
        );
        assert!((7.0..7.5).contains(&e.extent_deg), "{}", e.extent_deg);
        let e = sky_extent(doc("compound-with-time").region.as_ref())
            .unwrap()
            .unwrap();
        assert!((100.0..110.0).contains(&e.extent_deg), "{}", e.extent_deg);
        assert!(sky_extent(doc("allsky").region.as_ref()).unwrap().is_none());
        assert!(
            sky_extent(doc("timeinterval-allsky").region.as_ref())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_region_across_ra_zero_is_centered_on_itself() {
        // A Circle of radius 3 degrees at RA 1, Dec 0.
        let circle = CircleBuilder::new(
            SkyFrame::new(SkySystem::Icrs),
            vec![1.0_f64.to_radians(), 0.0],
        )
        .unwrap()
        .radius(3.0_f64.to_radians())
        .build()
        .unwrap();
        let e = sky_extent(&circle).unwrap().unwrap();
        let ra = e.center[0].to_degrees();
        assert!(!(1.5..=359.5).contains(&ra), "{ra}");
        assert!((5.5..6.5).contains(&e.extent_deg), "{}", e.extent_deg);
    }

    #[test]
    fn a_tiny_region_gets_the_minimum_extent() {
        for name in ["circle-arcsec", "position"] {
            let e = sky_extent(doc(name).region.as_ref()).unwrap().unwrap();
            assert!(e.extent_deg < MIN_EXTENT_DEG, "{name}: {}", e.extent_deg);
            let header = sky_header(Some(&e));
            let cdelt: f64 = header.lines().find(|l| l.starts_with("CDELT2")).unwrap()[10..]
                .trim()
                .parse()
                .unwrap();
            assert!(
                (cdelt - MIN_EXTENT_DEG / 0.8 / 1000.0).abs() < 1e-12,
                "{name}: {header}"
            );
            assert!(header.contains("'RA---TAN'"));
        }
    }

    #[test]
    fn the_header_is_ait_for_the_whole_sky() {
        let header = sky_header(None);
        assert!(
            header.contains("'RA---AIT'")
                && header.contains("CRVAL1  = 0")
                && header.contains("CDELT2  = 0.36"),
            "{header}"
        );
    }

    #[test]
    fn a_middling_extent_is_zea_at_its_scale() {
        let header = sky_header(Some(&SkyExtent {
            center: [0.0, 0.0],
            extent_deg: 60.0,
        }));
        assert!(
            header.contains("'RA---ZEA'")
                && header.contains("CDELT1  = -0.075")
                && header.contains("CDELT2  = 0.075"),
            "{header}"
        );
    }

    #[test]
    fn a_circle_near_the_pole_is_tan() {
        // A Circle of radius 1 degree at RA 30, Dec 89.5.
        let circle = CircleBuilder::new(
            SkyFrame::new(SkySystem::Icrs),
            vec![30.0_f64.to_radians(), 89.5_f64.to_radians()],
        )
        .unwrap()
        .radius(1.0_f64.to_radians())
        .build()
        .unwrap();
        let e = sky_extent(&circle).unwrap().unwrap();
        // The bounds of a Region over the pole span every RA, so the extent
        // is the RA span at the middle declination, wider than the diameter.
        assert!((1.9..30.0).contains(&e.extent_deg), "{}", e.extent_deg);
        let header = sky_header(Some(&e));
        assert!(header.contains("'RA---TAN'"), "{header}");
    }

    #[test]
    fn points_that_do_not_convert_are_an_error() {
        // A two-axis Frame would match the sky Frame as a template does, so
        // the points are in three axes, which no conversion takes to two.
        let points = PointListBuilder::new(
            BasicFrameBuilder::new(3).build().unwrap(),
            vec![vec![1.0, 2.0, 3.0]],
        )
        .unwrap()
        .build()
        .unwrap();
        let off_sky = SkyDocument {
            class: "PointList",
            region: Box::new(points),
            warnings: Vec::new(),
        };
        let gbox = graphics_box(800.0, 600.0, SKY_PLOT_BOX);
        let mut plot = build_sky_plot(&doc("position"), "position", "", gbox).unwrap();
        let mut grf = LogGrf::new(Vec::new());
        let err = draw_document(&mut plot, &mut grf, &off_sky).unwrap_err();
        assert_eq!(err.code(), ErrorCode::Nocnv, "{err}");
    }

    #[test]
    fn every_sky_document_draws_its_grid_and_outline_or_markers() {
        for case in stcs_cases() {
            let d = read_sky_document(case.text).unwrap().unwrap();
            let gbox = graphics_box(800.0, 600.0, SKY_PLOT_BOX);
            let mut plot = build_sky_plot(&d, case.name, "", gbox).unwrap();
            let mut grf = LogGrf::new(Vec::new());
            plot.draw_grid(&mut grf).unwrap();
            let grid_lines = String::from_utf8(grf.finish().unwrap())
                .unwrap()
                .matches("GLine")
                .count();
            assert!(grid_lines > 0, "{}: no grid", case.name);
            if case.name == "position" {
                let mut grf = LogGrf::new(Vec::new());
                draw_document(&mut plot, &mut grf, &d).unwrap();
                let text = String::from_utf8(grf.finish().unwrap()).unwrap();
                assert_eq!(text.matches("GMark").count(), 1, "{}", case.name);
                assert!(!text.contains("GLine"), "{}", case.name);
            } else {
                // LogGrf logs nothing for a closed line, so count SVG polylines.
                let mut grf = SvgGrf::new(Vec::new(), SvgOptions::default()).unwrap();
                draw_document(&mut plot, &mut grf, &d).unwrap();
                let text = String::from_utf8(grf.finish().unwrap()).unwrap();
                // A region with no bounds on the sky covers all of it and has no outline.
                let whole_sky = sky_extent(d.region.as_ref()).unwrap().is_none();
                assert_eq!(
                    text.contains("<polyline"),
                    !whole_sky,
                    "{}: outline drawn or not",
                    case.name
                );
            }
        }
    }
}
