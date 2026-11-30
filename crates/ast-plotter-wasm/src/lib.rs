// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The work of the AST FITS plotter page, in Rust.
//!
//! [`plot`] follows the steps of `fplottest.f`, the Fortran program behind the
//! page the C library's authors host: it reads a FITS header through a
//! FitsChan, writes the coordinate system back out as FITS-WCS cards and as
//! Native text, and draws an annotated grid of it as SVG.
//! `tools/oracle_fixtures/fits_plotter_probe.c` runs the same steps on the C
//! library, and the crate's tests compare the two.
//!
//! A header whose selected coordinate system has three axes is drawn as a
//! Plot3D instead: its grid is recorded once as a [`Scene3d`], which
//! [`project_svg`] draws as SVG from any viewpoint.

mod examples;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub use examples::{Example, parse_examples};

use starlink_ast::attributes::Attributes;
use starlink_ast::error::AstError;
use starlink_ast::frames::{Frame, FrameRef};
use starlink_ast::grf::{
    Orbit, ProjectOptions, Scene, SceneGrf3d, SvgGrf, SvgOptions, Window, legible_scale,
    project_scene,
};
use starlink_ast::plot::{Draw, Plot};
use starlink_ast::plot3d::{Draw3d, Plot3D};
use starlink_ast::{AnyObject, Channel, Encoding, FitsChan, NativeChannel};

/// The smallest image side [`plot`] draws, in pixels.
pub const MIN_SIZE: u32 = 16;
/// The largest image side [`plot`] draws, in pixels.
pub const MAX_SIZE: u32 = 4096;
/// The smallest window scale factor [`project_svg`] draws with.
pub const MIN_ZOOM: f32 = 0.2;
/// The largest window scale factor [`project_svg`] draws with.
pub const MAX_ZOOM: f32 = 10.0;

/// What to plot.
#[derive(Debug, Clone)]
pub struct PlotRequest {
    /// The FITS header, one card per line.
    pub header: String,
    /// Plot attribute settings, as a comma-separated list.
    pub plot_settings: String,
    /// FitsChan attribute settings, used when reading the header.
    pub fitschan_settings: String,
    /// The image width in pixels: a whole number from 16 to 4096, or the
    /// grid is an error naming the value given.
    pub width: f64,
    /// The image height in pixels, as for the width.
    pub height: f64,
    /// The version character of the axes to plot: `' '` for the primary
    /// axes, `'$'` for pixel coordinates, or the letter of alternate axes.
    pub version: char,
    /// Draw as the page shows the grid: as PGPLOT lays it out, on a centred
    /// square with a margin for the labels and text sized to it, and minus
    /// signs drawn as U+2212. Off, the SVG is the C library's logging
    /// backend's, byte for byte. Either way each label is drawn over a
    /// cleared box.
    pub page_look: bool,
}

/// The grid of a 3-D header as recorded once, from which [`project_svg`]
/// draws it from any viewpoint.
#[derive(Debug, Clone)]
pub struct Scene3d {
    /// What the Plot3D drew, in the world coordinates of its unit cube.
    pub scene: Scene,
    /// The window the automatic camera fits to the cube.
    pub window: Window,
    /// The center of the cube, about which an [`Orbit`] turns.
    pub center: [f32; 3],
    /// The orbit of the automatic camera.
    pub auto: Orbit,
}

/// The three outputs, and for a 3-D header the recorded grid. Each output is
/// the output text, or the messages that say why it could not be made, one
/// per line.
#[derive(Debug, Clone)]
pub struct PlotResult {
    /// The annotated grid, as an SVG document.
    pub svg: Result<String, String>,
    /// The header rewritten as FITS-WCS, one 80-character card per line,
    /// after the cards the read left behind.
    pub fits: Result<String, String>,
    /// The coordinate system as Native text.
    pub ast: Result<String, String>,
    /// The grid recorded as a scene, when the coordinate system plotted has
    /// three axes and its grid could be drawn; `svg` is then the scene seen
    /// by the automatic camera.
    pub scene: Option<Scene3d>,
}

/// The message lines of an error.
fn messages(e: &AstError) -> String {
    std::iter::once(e.message())
        .chain(e.context().iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The same failure for every output.
fn all(message: String) -> PlotResult {
    PlotResult {
        svg: Err(message.clone()),
        fits: Err(message.clone()),
        ast: Err(message),
        scene: None,
    }
}

/// `NAXISn` as `fplottest.f` reads it: the integer at the start of the
/// card's value field, or 100 if the keyword is absent or holds none.
fn naxis(fc: &mut FitsChan, key: &str) -> Result<i32, AstError> {
    fc.clear_card()?;
    let Some(card) = fc.find_fits(key, true)? else {
        return Ok(100);
    };
    let value = card.get(10..).unwrap_or("").trim_start();
    let digits = value
        .char_indices()
        .take_while(|&(i, c)| c.is_ascii_digit() || (i == 0 && (c == '+' || c == '-')))
        .last()
        .map_or(0, |(i, c)| i + c.len_utf8());
    Ok(value[..digits].parse().unwrap_or(100))
}

/// Reads the header: the FitsChan after the read, the object read and the
/// `NAXIS1` to `NAXIS3` values.
fn read(request: &PlotRequest) -> Result<(FitsChan, Option<AnyObject>, [i32; 3]), AstError> {
    let mut fc = FitsChan::new()?;
    fc.set_attributes(&request.fitschan_settings)?;
    for line in request.header.lines() {
        fc.put_fits(line, false)?;
    }
    let dims = [
        naxis(&mut fc, "NAXIS1")?,
        naxis(&mut fc, "NAXIS2")?,
        naxis(&mut fc, "NAXIS3")?,
    ];
    fc.clear_card()?;
    let object = fc.read()?;
    Ok((fc, object, dims))
}

/// The FITS-WCS cards: written at the start of the FitsChan, which is
/// rewound rather than emptied, then every card listed.
fn fits_text(fc: &mut FitsChan, object: &AnyObject) -> Result<String, String> {
    let mut run = || -> Result<Option<String>, AstError> {
        fc.clear_card()?;
        fc.set_encoding(Encoding::FitsWcs);
        if fc.write(object)? == 0 {
            return Ok(None);
        }
        fc.clear_card()?;
        let mut text = String::new();
        while let Some(card) = fc.find_fits("%f", true)? {
            text.push_str(&card);
            text.push('\n');
        }
        Ok(Some(text))
    };
    match run() {
        Ok(Some(text)) => Ok(text),
        Ok(None) => Err("Failed to create new FITS headers".to_string()),
        Err(e) => Err(messages(&e)),
    }
}

/// The object as Native text.
fn ast_text(object: &AnyObject) -> Result<String, String> {
    let mut channel = NativeChannel::with_string_sink();
    match channel.write(object) {
        Ok(0) => Err("Failed to write FrameSet to standard output".to_string()),
        Ok(_) => Ok(channel.into_string()),
        Err(e) => Err(messages(&e)),
    }
}

/// Makes current the Frame the version character names.
fn select_version(object: &mut AnyObject, version: char) -> Result<(), String> {
    if version == ' ' {
        return Ok(());
    }
    let not_found = || {
        format!(
            "The supplied FITS headers do not define a coordinate system with the \
             requested version character '{version}'."
        )
    };
    // A FitsChan read gives a FrameSet; anything else has no other axes.
    let AnyObject::FrameSet(fs) = object else {
        return Err(not_found());
    };
    if version == '$' {
        return fs.set_current(FrameRef::Base).map_err(|e| messages(&e));
    }
    let ident = version.to_string();
    for i in 1..=fs.nframe() {
        if fs
            .frame(FrameRef::Index(i))
            .map_err(|e| messages(&e))?
            .ident()
            == ident
        {
            return fs.set_current(FrameRef::Index(i)).map_err(|e| messages(&e));
        }
    }
    Err(not_found())
}

/// `fplottest.f`'s graphics box: the unit square of its equal-aspect PGPLOT
/// window less 5% on each side, then narrowed on one axis to the plot box's
/// aspect ratio, all in single precision as the Fortran is.
fn graphics_box(pbox: [f64; 4]) -> [f32; 4] {
    let mut g = [0.0f32, 0.0, 1.0, 1.0];
    let range = g[2] - g[0];
    g[0] += 0.05 * range;
    g[2] -= 0.05 * range;
    let range = g[3] - g[1];
    g[1] += 0.05 * range;
    g[3] -= 0.05 * range;
    let mut asp = ((pbox[3] - pbox[1]) as f32 / (pbox[2] - pbox[0]) as f32).abs();
    // Written as the Fortran tests it, so that a NaN ratio (a plot box with
    // no area) stays NaN and the Plot reports the box.
    #[allow(clippy::manual_range_contains)]
    if asp < 0.2 || asp > 5.0 {
        asp = 1.0;
    }
    if asp > 1.0 {
        let delta = (asp - 1.0) * (g[2] - g[0]) / (2.0 * asp);
        g[2] -= delta;
        g[0] += delta;
    } else {
        let delta = (1.0 - asp) * (g[3] - g[1]) / 2.0;
        g[3] -= delta;
        g[1] += delta;
    }
    g
}

/// An image side in pixels, or the message saying why `value` is not one.
fn pixels(name: &str, value: f64) -> Result<u32, String> {
    let range = format!("must be a whole number of pixels from {MIN_SIZE} to {MAX_SIZE}");
    if value.is_nan() {
        return Err(format!("The image {name} is not a number; it {range}."));
    }
    if value.fract() != 0.0 || value < f64::from(MIN_SIZE) || value > f64::from(MAX_SIZE) {
        return Err(format!("The image {name} {range}, not {value}."));
    }
    // A whole number from 16 to 4096, so the conversion is exact.
    Ok(value as u32)
}

/// The image size in pixels, or the messages saying why `width` or `height`
/// is not one.
fn image_size(width: f64, height: f64) -> Result<(u32, u32), String> {
    match (pixels("width", width), pixels("height", height)) {
        (Ok(w), Ok(h)) => Ok((w, h)),
        (w, h) => {
            let errors: Vec<String> = [w.err(), h.err()].into_iter().flatten().collect();
            Err(errors.join("\n"))
        }
    }
}

/// The annotated grid as SVG.
fn svg_text(request: &PlotRequest, frame: &dyn Frame, pbox: [f64; 4]) -> Result<String, String> {
    let (width, height) = image_size(request.width, request.height)?;
    let mut options = SvgOptions::default();
    options.width = width;
    options.height = height;
    options.equal_aspect = request.page_look;
    options.unicode = request.page_look;
    let run = || -> Result<Vec<u8>, AstError> {
        let mut grf = SvgGrf::new(Vec::new(), options)?;
        let mut plot = Plot::new(frame, graphics_box(pbox), pbox)?;
        plot.set_attributes(&request.plot_settings)?;
        plot.draw_grid(&mut grf)?;
        grf.finish()
    };
    let bytes = run().map_err(|e| messages(&e))?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

/// The size of the largest box of the aspect ratio of `window` that fits in
/// `width` by `height` pixels, in whole pixels and at least one pixel on each
/// side.
fn letterbox(window: &Window, width: u32, height: u32) -> (u32, u32) {
    let aspect = f64::from((window.x2() - window.x1()) / (window.y2() - window.y1())).abs();
    let (w, h) = (f64::from(width), f64::from(height));
    // The scaled side is no longer than the image's, so rounding it keeps it
    // within the image.
    let (bw, bh) = if w > aspect * h {
        ((aspect * h).round(), h)
    } else {
        (w, (w / aspect).round())
    };
    // Within 1 to the image's side, so the conversions are exact.
    (bw.clamp(1.0, w) as u32, bh.clamp(1.0, h) as u32)
}

/// The recorded grid seen from `orbit` about the cube's center, through the
/// automatic window scaled by `zoom` (above one shows more, below one less),
/// as an SVG document.
///
/// `zoom` is clamped to [`MIN_ZOOM`] to [`MAX_ZOOM`], and a value that is not
/// finite counts as 1.
///
/// The document is the largest box of the window's aspect ratio that fits
/// in `width` by `height` pixels, so the view is not stretched. `unicode`
/// draws minus signs as U+2212, as the page shows them.
/// Text is drawn screen-aligned, at the size it would have facing the
/// camera at its depth, over a box cleared on the page, so labels stay
/// readable however the view is turned.
///
/// # Errors
///
/// A message naming `width` or `height` when either is not a whole number
/// of pixels from 16 to 4096, or the messages of a failure to draw.
pub fn project_svg(
    scene3d: &Scene3d,
    orbit: &Orbit,
    zoom: f32,
    width: f64,
    height: f64,
    page_look: bool,
) -> Result<String, String> {
    let (width, height) = image_size(width, height)?;
    let zoom = if zoom.is_finite() {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    };
    let window = scene3d.window.scaled(zoom);
    let (box_w, box_h) = letterbox(&window, width, height);
    let mut svg = SvgOptions::default();
    svg.width = box_w;
    svg.height = box_h;
    svg.erase_under_text = true;
    svg.equal_aspect = false;
    svg.unicode = page_look;
    let mut project = ProjectOptions::default();
    project.page_width = box_w;
    project.page_height = box_h;
    project.erase = false;
    project.screen_aligned_text = true;
    let run = || -> Result<Vec<u8>, AstError> {
        let camera = orbit.camera(scene3d.center)?;
        let mut grf = SvgGrf::new(Vec::new(), svg)?;
        project_scene(&scene3d.scene, &camera, &window, &mut grf, &project)?;
        grf.finish()
    };
    let bytes = run().map_err(|e| messages(&e))?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

/// The 3-D scene of the last plot, which [`Kept::project`] draws again from
/// another viewpoint.
///
/// The browser binding keeps one, set from every plot's result, so that a
/// drag re-projects the scene without reading the header again.
#[derive(Debug, Clone, Default)]
pub struct Kept(Option<Scene3d>);

impl Kept {
    /// Keeps the scene of `result`, or none when `result` has no 3-D scene.
    pub fn set(&mut self, result: &PlotResult) {
        self.0.clone_from(&result.scene);
    }

    /// The kept scene seen from the orbit at `azimuth` and `elevation`, in
    /// degrees, at the automatic orbit's distance, through the automatic
    /// window scaled by `zoom`, perspective or orthographic, as an SVG
    /// document of at most `width` by `height` pixels.
    ///
    /// The elevation is clamped to -89 to 89 and `zoom` to [`MIN_ZOOM`] to
    /// [`MAX_ZOOM`]; an angle that is not finite keeps the automatic orbit's,
    /// and a zoom that is not finite counts as 1. `page_look` draws minus
    /// signs as U+2212.
    ///
    /// # Errors
    ///
    /// "no 3-D scene has been plotted" when no scene is kept, or the errors
    /// of [`project_svg`].
    #[allow(clippy::too_many_arguments)]
    pub fn project(
        &self,
        azimuth: f64,
        elevation: f64,
        zoom: f64,
        perspective: bool,
        width: f64,
        height: f64,
        page_look: bool,
    ) -> Result<String, String> {
        let scene3d = self
            .0
            .as_ref()
            .ok_or_else(|| "no 3-D scene has been plotted".to_string())?;
        let orbit = scene3d
            .auto
            .with_azimuth(azimuth as f32)
            .with_elevation(elevation as f32)
            .with_perspective(perspective);
        project_svg(scene3d, &orbit, zoom as f32, width, height, page_look)
    }

    /// The automatic orbit of the kept scene as `[azimuth, elevation, zoom,
    /// perspective]`: the angles in degrees, a zoom of 1 and perspective as
    /// 1 or 0; none when no scene is kept.
    pub fn orbit_params(&self) -> Option<[f64; 4]> {
        self.0.as_ref().map(auto_orbit_params)
    }
}

/// The automatic orbit of `scene3d` as `[azimuth, elevation, zoom,
/// perspective]`: the angles in degrees, a zoom of 1 and perspective as 1 or
/// 0, the arguments of [`Kept::project`] that draw the scene as [`plot`] did.
pub fn auto_orbit_params(scene3d: &Scene3d) -> [f64; 4] {
    let auto = &scene3d.auto;
    [
        f64::from(auto.azimuth()),
        f64::from(auto.elevation()),
        1.0,
        if auto.is_perspective() { 1.0 } else { 0.0 },
    ]
}

/// The grid of a 3-D coordinate system: a Plot3D over the unit cube with
/// the plot box of the pixels, recorded at the legible scale of the cube's
/// automatic window, and the cube's automatic camera.
fn record_3d(request: &PlotRequest, frame: &dyn Frame, dims: [i32; 3]) -> Result<Scene3d, String> {
    let [n1, n2, n3] = dims.map(|n| f64::from(n) + 0.5);
    let pbox = [0.5, 0.5, 0.5, n1, n2, n3];
    let (lbnd, ubnd) = ([0.0f32; 3], [1.0f32; 3]);
    let gbox = [lbnd[0], lbnd[1], lbnd[2], ubnd[0], ubnd[1], ubnd[2]];
    let run = || -> Result<Scene3d, AstError> {
        let mut plot = Plot3D::new(frame, gbox, pbox)?;
        plot.set_attributes(&request.plot_settings)?;
        let (auto, window, center) = Orbit::auto(lbnd, ubnd)?;
        let mut grf = SceneGrf3d::new();
        grf.set_scale(legible_scale(&window));
        plot.draw_grid(&mut grf)?;
        let scene = grf.finish();
        Ok(Scene3d {
            scene,
            window,
            center,
            auto,
        })
    };
    run().map_err(|e| messages(&e))
}

/// Reads the header and makes the three outputs, as `fplottest.f` does.
///
/// A failure to read the header, or a header with no coordinate system,
/// fails every output; otherwise each output fails or succeeds on its own.
///
/// When the coordinate system to plot has three axes, its grid is a Plot3D
/// in the unit cube, recorded in the result's `scene`, and `svg` is
/// [`project_svg`]'s drawing of it from the automatic camera.
pub fn plot(request: &PlotRequest) -> PlotResult {
    let (mut fc, object, dims) = match read(request) {
        Ok(read) => read,
        Err(e) => return all(messages(&e)),
    };
    let Some(mut object) = object else {
        return all("!!! No object read from file!!!".to_string());
    };
    let fits = fits_text(&mut fc, &object);
    let ast = ast_text(&object);
    let mut scene = None;
    let svg = select_version(&mut object, request.version).and_then(|()| {
        // The message C's Plot constructor gives for an object that is not
        // a Frame, as its pointer check (astMAKE_CHECK) words it.
        let frame = object.as_frame().ok_or_else(|| {
            format!(
                "Pointer to Frame required, but pointer to {} given.",
                object.class_name()
            )
        })?;
        if frame.naxes() == 3 {
            let scene3d = record_3d(request, frame, dims)?;
            let svg = project_svg(
                &scene3d,
                &scene3d.auto,
                1.0,
                request.width,
                request.height,
                request.page_look,
            )?;
            scene = Some(scene3d);
            return Ok(svg);
        }
        let pbox = [0.5, 0.5, f64::from(dims[0]) + 0.5, f64::from(dims[1]) + 0.5];
        svg_text(request, frame, pbox)
    });
    PlotResult {
        svg,
        fits,
        ast,
        scene,
    }
}
