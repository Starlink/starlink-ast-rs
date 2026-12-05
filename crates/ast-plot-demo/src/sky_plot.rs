// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The sky plot of an STC-S document: an ICRS grid synthesized around the
//! document's sky Region, with the Region's outline or points drawn on it.
//!
//! The grid comes from a FITS header made up for the purpose.
//! Its projection and scale follow the Region's extent, so that the Region fills most of the image.
//! A Region with no finite extent is drawn on the whole sky.

use starlink_ast::constants::BAD_VALUE;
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
    /// Twice the region's largest angular radius about its center, in degrees.
    pub extent_deg: f64,
}

/// Whether a sky Region covers the whole sky, judged by its bounds.
///
/// It does when it has fewer than two axes, when a bound is not finite (an unbounded axis has the largest finite value of either sign), or when the upper declination bound is below the lower, as a region with no bounds on the sky has.
///
/// # Errors
///
/// Any error the Region gives for its bounds.
pub fn is_whole_sky(region: &dyn Region) -> AstResult<bool> {
    let (lbnd, ubnd) = region.get_region_bounds()?;
    if lbnd.len() < 2 || ubnd.len() < 2 {
        return Ok(true);
    }
    let bounded = |v: &f64| v.is_finite() && v.abs() < f64::MAX;
    Ok(!lbnd[..2].iter().chain(&ubnd[..2]).all(bounded) || ubnd[1] < lbnd[1])
}

/// The center and extent of a sky Region from its boundary mesh.
///
/// The center is the barycenter on the sphere of the Region's boundary mesh: the normalized sum of the mesh points' unit vectors.
/// The extent is twice the largest angular distance from that center to a mesh point, so the Region's largest radius about its center fits in half the extent.
/// This is the rule CDS uses to frame a MOC (the barycenter and the largest distance from it to the vertices), built here from AST's own mesh.
/// A PointList's mesh is its points.
///
/// Returns `None` when [`is_whole_sky`] holds, or when the unit vectors sum to almost nothing, so that the mesh has no center, as for a Region symmetric about the sphere's center such as a hemisphere.
///
/// # Errors
///
/// Any error the Region gives for its bounds or its mesh.
pub fn sky_extent(region: &dyn Region) -> AstResult<Option<SkyExtent>> {
    if is_whole_sky(region)? {
        return Ok(None);
    }
    let mesh = region.region_mesh()?;
    let points: Vec<[f64; 3]> = mesh
        .axis(0)
        .iter()
        .zip(mesh.axis(1))
        .filter(|&(&ra, &dec)| ra != BAD_VALUE && dec != BAD_VALUE)
        .map(|(&ra, &dec)| unit_vector(ra, dec))
        .collect();
    let sum = points
        .iter()
        .fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
    let norm = dot(&sum, &sum).sqrt();
    // A demo-only guard with no C analogue: `sum` is the unnormalized sum of the mesh's unit
    // vectors, so it scales with the point count, and unit vectors that cancel (a hemisphere,
    // a great-circle boundary) sum to floating-point residue, about 1e-12 for a 200-point
    // hemisphere mesh; the floor only catches that residue.
    if norm < 1e-9 {
        return Ok(None);
    }
    let c = [sum[0] / norm, sum[1] / norm, sum[2] / norm];
    let radius = points
        .iter()
        .map(|p| {
            let x = cross(&c, p);
            dot(&x, &x).sqrt().atan2(dot(&c, p))
        })
        .fold(0.0, f64::max);
    let ra = c[1].atan2(c[0]).rem_euclid(std::f64::consts::TAU);
    let dec = c[2].atan2(c[0].hypot(c[1]));
    Ok(Some(SkyExtent {
        center: [ra, dec],
        extent_deg: (2.0 * radius).to_degrees(),
    }))
}

/// The unit vector of the position `(ra, dec)` in radians.
fn unit_vector(ra: f64, dec: f64) -> [f64; 3] {
    [dec.cos() * ra.cos(), dec.cos() * ra.sin(), dec.sin()]
}

fn dot(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: &[f64; 3], b: &[f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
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
        // `Ellipse ICRS 10 20 4 2 30`: semi-axes of 4 and 2 degrees about
        // (10, 20), so the mesh's barycenter is the ellipse's center and its
        // largest radius the semi-major axis, an extent of the major-axis
        // diameter, 8 degrees (measured 8.000).
        let e = sky_extent(doc("ellipse").region.as_ref()).unwrap().unwrap();
        assert!(
            (e.center[0].to_degrees() - 10.0).abs() < 0.01
                && (e.center[1].to_degrees() - 20.0).abs() < 0.01,
            "{:?}",
            e.center
        );
        assert!((7.95..8.05).contains(&e.extent_deg), "{}", e.extent_deg);
        // The union of circles spread over 70 degrees of RA: the extent is the
        // diameter of the smallest circle about the barycenter that holds
        // every mesh point, wider than the bounds' span (measured 136.99).
        let e = sky_extent(doc("compound-with-time").region.as_ref())
            .unwrap()
            .unwrap();
        assert!((136.5..137.5).contains(&e.extent_deg), "{}", e.extent_deg);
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
    fn the_projection_of_the_regions_near_a_switch() {
        // These measure 145 to 147 degrees, a few degrees below the switch
        // from ZEA to AIT at 150.
        for name in [
            "compound-union",
            "adass2010-figure1",
            "adass2010-figure1-nobox",
        ] {
            let e = sky_extent(doc(name).region.as_ref()).unwrap().unwrap();
            assert_eq!(
                projection_for(Some(e.extent_deg)),
                "ZEA",
                "{name}: {}",
                e.extent_deg
            );
        }
        // These measure 26.7 degrees, the diagonal of a 20-degree box, a few
        // degrees below the switch from TAN to ZEA at 30.
        for name in [
            "two-axis-box",
            "position-interval",
            "position-interval-fillfactor",
        ] {
            let e = sky_extent(doc(name).region.as_ref()).unwrap().unwrap();
            assert_eq!(
                projection_for(Some(e.extent_deg)),
                "TAN",
                "{name}: {}",
                e.extent_deg
            );
        }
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
        // The bounds of a Region over the pole span every RA, but its mesh
        // centers it on itself, with its diameter as the extent.
        let c = unit_vector(30.0_f64.to_radians(), 89.5_f64.to_radians());
        let x = unit_vector(e.center[0], e.center[1]);
        let sep = dot(&cross(&c, &x), &cross(&c, &x))
            .sqrt()
            .atan2(dot(&c, &x));
        assert!(sep.to_degrees() < 0.01, "{:?}", e.center);
        assert!((1.9..2.1).contains(&e.extent_deg), "{}", e.extent_deg);
        let header = sky_header(Some(&e));
        assert!(header.contains("'RA---TAN'"), "{header}");
    }

    #[test]
    fn a_hemisphere_has_no_center() {
        // A Circle of radius 90 degrees about RA 0, Dec 0: its boundary is a
        // great circle, whose mesh's unit vectors sum to nothing.
        let hemisphere = CircleBuilder::new(SkyFrame::new(SkySystem::Icrs), vec![0.0, 0.0])
            .unwrap()
            .radius(90.0_f64.to_radians())
            .build()
            .unwrap();
        assert!(!is_whole_sky(&hemisphere).unwrap());
        assert!(sky_extent(&hemisphere).unwrap().is_none());
        assert!(is_whole_sky(doc("allsky").region.as_ref()).unwrap());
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
                // A region with no bounds on the sky covers all of it and has no outline;
                // every other corpus region's mesh has a center.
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
