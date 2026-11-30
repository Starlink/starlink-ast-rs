// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The plotter's three outputs against `tools/oracle_fixtures/fits_plotter_probe.c`,
//! which runs the steps of `fplottest.f` on the C library.
//!
//! Each fixture holds the output text, or a first line `ERROR` and then the
//! message lines that `PlotResult` carries in `Err`.
//!
//! The cube's grid is a Plot3D, while the probe's `svg` fixture is C's 2-D
//! Plot of the header's first two axes, so the comparison with C covers the
//! cube's `fits` and `ast`; `cube_svg_equals_the_projectors` checks its grid
//! instead.

use std::path::{Path, PathBuf};

use ast_plotter::{
    Example, Kept, PlotRequest, PlotResult, Scene3d, parse_examples, plot, project_svg,
};
use starlink_ast::FitsChan;
use starlink_ast::channel::Channel;
use starlink_ast::grf::{
    Camera, Orbit, ProjectOptions, SceneGrf3d, SvgGrf, SvgOptions, Window, legible_scale,
    project_scene,
};
use starlink_ast::plot3d::{Draw3d, Plot3D};

/// Outputs that do not match the C library yet: the case, the output and
/// the reason. Each is a port defect found by this comparison, recorded in
/// `PLAN.md`; `exclusions_still_differ` fails when one starts to match.
const PLOTTER_EXCLUDED: &[(&str, &str, &str)] = &[
    ("solar", "fits", PV_IN_PLACE),
    ("solar_version_a", "fits", PV_IN_PLACE),
    ("solar_version_pixel", "fits", PV_IN_PLACE),
    ("solar", "ast", ROTATION_INVERSE),
    ("solar_version_a", "ast", ROTATION_INVERSE),
    ("solar_version_pixel", "ast", ROTATION_INVERSE),
    ("cobe", "svg", COBE_CURVE),
];

const PV_IN_PLACE: &str = "C's FITS-WCS write puts PV2_1B over the card the read used, \
    after CRVAL2B and with the header's comment; the port writes it as a new card after \
    the CDELTs";
const ROTATION_INVERSE: &str = "the heliographic 3x3 rotation MatrixMap: C's inverse \
    values IM0, IM6 and IM8 differ from the forward matrix's transpose by 1 to 2 ULP, \
    the port's are the transpose exactly";
/// Outputs not compared with the C library, with the reason: unlike
/// `PLOTTER_EXCLUDED`, these are not defects.
const NOT_COMPARED: &[(&str, &str, &str)] = &[("cube", "svg", CUBE_IS_3D)];

const CUBE_IS_3D: &str = "the probe draws the cube with C's 2-D Plot, which plots the \
    first two axes of a Frame of three; the port draws it as a Plot3D, compared with the \
    projector by cube_svg_equals_the_projectors";
const COBE_CURVE: &str = "on Linux the port matches C's output for this case at both \
    6691f492 and d471b8a1, but against this macOS capture 12 polylines and 2 labels \
    differ (closed parallels start at other points around their circles, and some tick \
    marks are drawn differently); whether that comes from the port's arithmetic or from \
    C's platform dependence is not established; the file also predates PR 118's blanking \
    polygons and whole-degree rotations; recapture it on macOS with fits_plotter_probe \
    and re-examine";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn examples() -> Vec<Example> {
    let text = std::fs::read_to_string(root().join("web/plotter/examples.txt")).unwrap();
    parse_examples(&text)
}

fn example(name: &str) -> Example {
    examples()
        .into_iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no example {name}"))
}

fn request(
    header: &str,
    plot_settings: &str,
    fitschan_settings: &str,
    version: char,
) -> PlotRequest {
    PlotRequest {
        header: header.to_string(),
        plot_settings: plot_settings.to_string(),
        fitschan_settings: fitschan_settings.to_string(),
        width: 600.0,
        height: 600.0,
        version,
        page_look: false,
    }
}

/// Every case the probe writes, with its inputs, as the probe makes them.
fn cases() -> Vec<(String, PlotRequest)> {
    let mut cases: Vec<(String, PlotRequest)> = examples()
        .iter()
        .map(|e| {
            (
                e.name.to_lowercase(),
                request(&e.header, &e.settings, "", e.version),
            )
        })
        .collect();
    let derive = |from: &str, settings: Option<&str>, fsettings: &str, version: char| {
        let e = example(from);
        request(
            &e.header,
            settings.unwrap_or(&e.settings),
            fsettings,
            version,
        )
    };
    cases.push(("solar_version_a".into(), derive("SOLAR", None, "", 'A')));
    cases.push(("solar_version_pixel".into(), derive("SOLAR", None, "", '$')));
    cases.push(("bad_version".into(), derive("AITOFF", None, "", 'Z')));
    cases.push((
        "bad_plot_setting".into(),
        derive("AITOFF", Some("Fred=1"), "", ' '),
    ));
    cases.push((
        "bad_fitschan_setting".into(),
        derive("AITOFF", None, "Encoding=nonsense", ' '),
    ));
    cases.push((
        "no_wcs".into(),
        request("SIMPLE  =                    T\n", "", "", ' '),
    ));
    // Headers the probe makes: AITOFF with no pixels and with a string
    // NAXIS1, and a ZoomMap in the Native encoding.
    let made = |case: &str| {
        let path = root().join(format!(
            "crates/ast-plotter-wasm/tests/fixtures/{case}.head"
        ));
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    cases.push((
        "zero_naxis".into(),
        request(&made("zero_naxis"), &example("AITOFF").settings, "", ' '),
    ));
    cases.push((
        "string_naxis1".into(),
        request(&made("string_naxis1"), &example("AITOFF").settings, "", ' '),
    ));
    cases.push((
        "native_zoommap".into(),
        request(&made("native_zoommap"), "", "", ' '),
    ));
    cases
}

/// A fixture as the `Result` the plotter returns.
fn fixture(case: &str, ext: &str) -> Result<String, String> {
    let path = root().join(format!(
        "crates/ast-plotter-wasm/tests/fixtures/{case}.{ext}"
    ));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    match text.strip_prefix("ERROR\n") {
        Some(messages) => Err(messages.strip_suffix('\n').unwrap_or(messages).to_string()),
        None => Ok(text),
    }
}

fn outputs(result: &PlotResult) -> [(&'static str, &Result<String, String>); 3] {
    [
        ("fits", &result.fits),
        ("ast", &result.ast),
        ("svg", &result.svg),
    ]
}

/// The outputs of a case that differ from the C library's: each output's
/// name and the two texts.
fn differences(case: &str, request: &PlotRequest) -> Vec<(&'static str, String)> {
    let result = plot(request);
    outputs(&result)
        .into_iter()
        .filter(|(ext, got)| **got != fixture(case, ext))
        .map(|(ext, got)| {
            let shown = format!(
                "{case}.{ext}:\n--- port\n{}\n--- C\n{}",
                show(got),
                show(&fixture(case, ext))
            );
            (ext, shown)
        })
        .collect()
}

fn excluded(case: &str, ext: &str) -> bool {
    PLOTTER_EXCLUDED
        .iter()
        .any(|(c, e, _)| *c == case && *e == ext)
}

fn not_compared(case: &str, ext: &str) -> bool {
    NOT_COMPARED.iter().any(|(c, e, _)| *c == case && *e == ext)
}

fn show(r: &Result<String, String>) -> String {
    match r {
        Ok(text) => text.chars().take(2000).collect(),
        Err(messages) => format!("ERROR\n{messages}"),
    }
}

#[test]
fn outputs_match_the_c_library() {
    let cases = cases();
    assert_eq!(cases.len(), 18);
    let failures: Vec<String> = cases
        .iter()
        .flat_map(|(name, request)| {
            differences(name, request)
                .into_iter()
                .filter(|(ext, _)| !excluded(name, ext) && !not_compared(name, ext))
                .map(|(_, shown)| shown)
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn exclusions_still_differ() {
    let cases = cases();
    for (name, ext, reason) in PLOTTER_EXCLUDED {
        let (_, request) = cases
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("excluded case {name} does not exist"));
        assert!(
            differences(name, request).iter().any(|(e, _)| e == ext),
            "{name}.{ext} now matches C; remove it from PLOTTER_EXCLUDED ({reason})"
        );
    }
}

#[test]
fn a_header_with_no_wcs_reports_no_object() {
    let result = plot(&request("SIMPLE  =                    T\n", "", "", ' '));
    for (ext, got) in outputs(&result) {
        assert_eq!(
            *got,
            Err("!!! No object read from file!!!".to_string()),
            "{ext}"
        );
    }
}

#[test]
fn markup_in_a_title_is_escaped() {
    let e = example("AITOFF");
    let settings = format!("{}, Title=a<b", e.settings);
    let svg = plot(&request(&e.header, &settings, "", ' ')).svg.unwrap();
    assert!(svg.contains(">a&lt;b</text>"), "{svg}");
}

#[test]
fn absurd_sizes_are_errors() {
    let e = example("AITOFF");
    let good = plot(&request(&e.header, &e.settings, "", ' '));
    let range = "must be a whole number of pixels from 16 to 4096";
    let cases = [
        (0.0, 600.0, format!("The image width {range}, not 0.")),
        (-5.0, 600.0, format!("The image width {range}, not -5.")),
        (600.5, 600.0, format!("The image width {range}, not 600.5.")),
        (4097.0, 600.0, format!("The image width {range}, not 4097.")),
        (
            1e12,
            600.0,
            format!("The image width {range}, not 1000000000000."),
        ),
        (
            f64::NAN,
            600.0,
            format!("The image width is not a number; it {range}."),
        ),
        (600.0, 15.0, format!("The image height {range}, not 15.")),
        (
            0.0,
            -1.0,
            format!("The image width {range}, not 0.\nThe image height {range}, not -1."),
        ),
    ];
    for (width, height, message) in cases {
        let mut r = request(&e.header, &e.settings, "", ' ');
        r.width = width;
        r.height = height;
        let result = plot(&r);
        assert_eq!(result.svg, Err(message), "{width} by {height}");
        assert_eq!(result.fits, good.fits);
        assert_eq!(result.ast, good.ast);
    }
    let mut r = request(&e.header, &e.settings, "", ' ');
    r.width = 16.0;
    r.height = 4096.0;
    assert!(plot(&r).svg.is_ok(), "16 by 4096 is allowed");
}

#[test]
fn the_examples_file_has_the_nine_examples() {
    let names: Vec<String> = examples().into_iter().map(|e| e.name).collect();
    assert_eq!(
        names,
        [
            "AITOFF", "COBE", "HPX", "ORIGIN", "SCP", "SPEC2D", "SOLAR", "NCP", "CUBE"
        ]
    );
}

/// The cube example plotted as the page plots it.
fn cube() -> PlotResult {
    let e = example("CUBE");
    let mut req = request(&e.header, &e.settings, "", e.version);
    req.page_look = true;
    plot(&req)
}

#[test]
fn cube_is_3d_and_renders_at_the_auto_camera() {
    let result = cube();
    assert!(result.scene.is_some());
    let svg = result.svg.unwrap();
    assert!(svg.contains("<polyline"), "{svg}");
    // The label of the third, spectral, axis, which a 2-D plot of the first
    // two axes does not draw.
    assert!(svg.contains(">Frequency (Hz)</text>"), "{svg}");
    // Text is drawn screen-aligned at the size it has facing the camera at
    // its depth, recorded at a legible scale, so every string is at least
    // 10 pixels whichever way its face is turned.
    let texts: Vec<&str> = svg.lines().filter(|l| l.starts_with("<text")).collect();
    assert!(!texts.is_empty(), "{svg}");
    for line in &texts {
        assert!(font_size(line) >= 10, "{line}");
    }
    // The cube sets no text size, so seen orthographically, where the size
    // a text has facing the camera does not depend on its depth, its labels
    // on faces turned every way are drawn at one size, within the rounding
    // of the backend's whole pixels: a character a fiftieth of the window
    // high is the projector's nominal size, drawn at the backend's nominal
    // 14 pixels.
    let scene3d = result.scene.as_ref().unwrap();
    let orthographic = scene3d.auto.with_perspective(false);
    let svg = project_svg(scene3d, &orthographic, 1.0, 600.0, 600.0, true).unwrap();
    let sizes: Vec<u32> = svg
        .lines()
        .filter(|l| l.starts_with("<text"))
        .map(font_size)
        .collect();
    assert!(sizes.len() > 2, "{svg}");
    let (min, max) = (sizes.iter().min().unwrap(), sizes.iter().max().unwrap());
    assert!(max - min <= 1, "{sizes:?}");
}

/// The `font-size` of the SVG `<text>` element `line`.
fn font_size(line: &str) -> u32 {
    let key = " font-size=\"";
    let start = line
        .find(key)
        .unwrap_or_else(|| panic!("font-size in {line}"))
        + key.len();
    let end = start + line[start..].find('"').unwrap();
    line[start..end].parse().unwrap()
}

/// C's `svg` for the cube is a 2-D grid of its first two axes, which the
/// port's Plot3D drawing differs from, as `NOT_COMPARED` says.
#[test]
fn the_cubes_c_svg_is_a_2d_grid() {
    let c = fixture("cube", "svg").unwrap();
    assert!(c.contains("<polyline"), "{c}");
    assert!(c.contains(">Right ascension</text>"), "{c}");
    assert!(!c.contains("Frequency"), "{c}");
    let e = example("CUBE");
    let port = plot(&request(&e.header, &e.settings, "", e.version)).svg;
    assert_ne!(port, Ok(c));
}

/// The binding's drawing of the cube equals the projector's, for a Plot3D,
/// scene and camera built here from the header: the plot box of the pixels
/// in the unit cube, recorded at the legible scale of its automatic window
/// and seen by the cube's
/// automatic camera on the largest page of its window's aspect within 600 by
/// 600 pixels, with text screen-aligned over a box the page clears.
#[test]
fn cube_svg_equals_the_projectors() {
    let e = example("CUBE");
    let object = FitsChan::from_header(&e.header)
        .and_then(|mut fc| fc.read())
        .unwrap()
        .unwrap();
    let frame = object.as_frame().unwrap();
    let mut plot3d = Plot3D::new(
        frame,
        [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        [0.5, 0.5, 0.5, 100.5, 100.5, 100.5],
    )
    .unwrap();
    let (orbit, window, center) = Orbit::auto([0.0; 3], [1.0; 3]).unwrap();
    let mut recorder = SceneGrf3d::new();
    recorder.set_scale(legible_scale(&window));
    plot3d.draw_grid(&mut recorder).unwrap();
    let scene = recorder.finish();
    let camera = orbit.camera(center).unwrap();
    let aspect = (window.x2() - window.x1()) / (window.y2() - window.y1());
    let (width, height) = if aspect < 1.0 {
        ((600.0 * aspect).round() as u32, 600)
    } else {
        (600, (600.0 / aspect).round() as u32)
    };
    let mut svg_options = SvgOptions::default();
    svg_options.width = width;
    svg_options.height = height;
    svg_options.erase_under_text = true;
    svg_options.equal_aspect = false;
    svg_options.unicode = true;
    let mut options = ProjectOptions::default();
    options.page_width = width;
    options.page_height = height;
    options.erase = false;
    options.screen_aligned_text = true;
    let mut grf = SvgGrf::new(Vec::new(), svg_options).unwrap();
    project_scene(&scene, &camera, &window, &mut grf, &options).unwrap();
    let expected = String::from_utf8(grf.finish().unwrap()).unwrap();
    assert_eq!(cube().svg, Ok(expected));
}

#[test]
fn project_svg_clamps_the_zoom() {
    let result = cube();
    let s = result.scene.as_ref().unwrap();
    let at = |zoom: f32| project_svg(s, &s.auto, zoom, 600.0, 600.0, true).unwrap();
    assert_eq!(at(0.0), at(0.2));
    assert_eq!(at(100.0), at(10.0));
    assert_eq!(at(f32::NAN), at(1.0));
    assert_eq!(at(f32::INFINITY), at(1.0));
    assert_ne!(at(2.0), at(1.0));
}

#[test]
fn naxis_3_with_a_2d_frame_stays_2d() {
    let e = example("AITOFF");
    let header = format!(
        "NAXIS   =                    3\n{}NAXIS3  =                   10\n",
        e.header
    );
    let result = plot(&request(&header, &e.settings, "", e.version));
    assert!(result.scene.is_none());
    let plain = plot(&request(&e.header, &e.settings, "", e.version));
    assert!(plain.svg.is_ok(), "{:?}", plain.svg);
    assert_eq!(result.svg, plain.svg);
}

/// The width and height an SVG document declares.
fn svg_size(svg: &str) -> (u32, u32) {
    let attr = |name: &str| -> u32 {
        let key = format!(" {name}=\"");
        let start = svg.find(&key).unwrap() + key.len();
        let end = start + svg[start..].find('"').unwrap();
        svg[start..end].parse().unwrap()
    };
    (attr("width"), attr("height"))
}

#[test]
fn the_svg_keeps_the_windows_aspect() {
    let result = cube();
    let mut scene3d: Scene3d = result.scene.unwrap();
    // An orthographic camera looking down on a 2 by 1 rectangle fits a
    // window of aspect 2:1.
    let camera = Camera::new([0.0, 0.0, 10.0], [0.0; 3], [0.0, 1.0, 0.0], 0.0).unwrap();
    scene3d.window = Window::fit(&camera, [-1.0, -0.5, 0.0], [1.0, 0.5, 0.0]).unwrap();
    let svg = project_svg(&scene3d, &scene3d.auto, 1.0, 600.0, 600.0, true).unwrap();
    assert_eq!(svg_size(&svg), (600, 300));
    let svg = project_svg(&scene3d, &scene3d.auto, 1.0, 400.0, 600.0, true).unwrap();
    assert_eq!(svg_size(&svg), (400, 200));
    let svg = project_svg(&scene3d, &scene3d.auto, 1.0, 600.0, 100.0, true).unwrap();
    assert_eq!(svg_size(&svg), (200, 100));
}

/// Drawn as the page draws it, a negative label's minus sign is U+2212, as
/// long as a digit, and the hyphens of the title are left alone; drawn as
/// C's logging backend draws it, the sign is an ASCII hyphen, as in C's own
/// SVG.
#[test]
fn the_page_draws_minus_signs_as_minus_signs() {
    let e = example("ORIGIN");
    let mut req = request(&e.header, &e.settings, "", e.version);
    req.page_look = true;
    let svg = plot(&req).svg.unwrap();
    assert!(svg.contains(">\u{2212}0</text>"), "{svg}");
    assert!(!svg.contains(">-0</text>"), "{svg}");
    let e = example("AITOFF");
    let mut req = request(&e.header, &e.settings, "", e.version);
    req.page_look = true;
    let svg = plot(&req).svg.unwrap();
    assert!(svg.contains(">\u{2212}30</text>"), "{svg}");
    assert!(svg.contains("Hammer-Aitoff"), "{svg}");
    req.page_look = false;
    let svg = plot(&req).svg.unwrap();
    assert!(svg.contains(">-30</text>"), "{svg}");
    assert!(!svg.contains('\u{2212}'), "{svg}");
}

/// A kept scene, as the browser binding keeps the last plot's.
fn kept_cube() -> Kept {
    let mut kept = Kept::default();
    kept.set(&cube());
    kept
}

#[test]
fn project_after_a_2d_plot_is_an_error() {
    let mut kept = kept_cube();
    assert!(kept.orbit_params().is_some());
    assert!(
        kept.project(30.0, 20.0, 1.0, true, 600.0, 600.0, true)
            .is_ok()
    );
    let e = example("AITOFF");
    let result = plot(&request(&e.header, &e.settings, "", e.version));
    assert!(result.svg.is_ok(), "{:?}", result.svg);
    kept.set(&result);
    assert_eq!(kept.orbit_params(), None);
    assert_eq!(
        kept.project(30.0, 20.0, 1.0, true, 600.0, 600.0, true),
        Err("no 3-D scene has been plotted".to_string())
    );
    assert_eq!(
        Kept::default().project(30.0, 20.0, 1.0, true, 600.0, 600.0, true),
        Err("no 3-D scene has been plotted".to_string())
    );
}

#[test]
fn project_clamps_the_orbit() {
    let kept = kept_cube();
    let at = |elevation: f64, zoom: f64| {
        kept.project(30.0, elevation, zoom, true, 600.0, 600.0, true)
            .unwrap()
    };
    assert_eq!(at(95.0, 1.0), at(89.0, 1.0));
    assert_eq!(at(-95.0, 1.0), at(-89.0, 1.0));
    assert_ne!(at(80.0, 1.0), at(89.0, 1.0));
    assert_eq!(at(20.0, 0.0), at(20.0, 0.2));
    assert_eq!(at(20.0, 100.0), at(20.0, 10.0));
    assert_eq!(at(20.0, f64::NAN), at(20.0, 1.0));
    assert_eq!(at(20.0, f64::INFINITY), at(20.0, 1.0));
}

#[test]
fn project_at_the_auto_orbit_equals_the_plot_svg() {
    let kept = kept_cube();
    let result = cube();
    let auto = result.scene.as_ref().unwrap().auto;
    let [azimuth, elevation, zoom, perspective] = kept.orbit_params().unwrap();
    assert_eq!(
        [azimuth, elevation, zoom, perspective],
        [
            f64::from(auto.azimuth()),
            f64::from(auto.elevation()),
            1.0,
            if auto.is_perspective() { 1.0 } else { 0.0 }
        ]
    );
    let svg = kept.project(
        azimuth,
        elevation,
        zoom,
        perspective != 0.0,
        600.0,
        600.0,
        true,
    );
    assert_eq!(svg, result.svg);
}

#[test]
fn project_uses_zoom_and_perspective() {
    let kept = kept_cube();
    let at = |zoom: f64, perspective: bool| {
        kept.project(30.0, 20.0, zoom, perspective, 600.0, 600.0, true)
            .unwrap()
    };
    assert_ne!(at(2.0, true), at(1.0, true));
    assert_ne!(at(1.0, false), at(1.0, true));
}
